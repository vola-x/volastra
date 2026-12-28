//! Property templates in the app, without GPUI: the Property Templates dialog's state and
//! commands, and a model using, updating and removing a template.
//!
//! The dialog edits a [`Draft`] of each template, its core properties'
//! settings apart from its own properties. What is typed is kept as it is
//! typed, never refused: a property or template with no name, a start not
//! of its kind, a Choice with nothing to choose from are problems
//! ([`Draft::problems`], [`Template::problems`]) said where they are, and
//! Save waits until there are none. A row added stays until it is deleted.
//!
//! The user's own templates are the library's (`Library::property_templates`,
//! library.json), as bend tables are: the dialog works on a copy of the
//! whole list, Save keeps it in the library and Cancel drops it, so a
//! change to a library template is the library's and no model's. A model
//! keeps a copy of the one it uses (`property.use_template`, one step of its
//! Undo), which never follows the library by itself: its panel offers
//! Update when the library's has moved on.
//!
//! The organisation's templates are the PDM's (`property_templates.*`), kept as its bend tables are: each save a
//! revision. The dialog lists them first while signed in, and Save sends
//! each one changed as its next revision (an admin's alone; the server
//! refuses anyone else). A model on an older revision keeps it, its panel
//! saying a newer one is in the PDM, with Update.
//!
//! View: `templates_view.rs`; the panel's section: `properties_panel.rs`.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::text_field::{KeyMods, TextField};
use cad_brand::pdm;
use cad_core::materials::template_id;
use cad_core::properties::{
    Kind, Template, TemplateFrom, TemplateProblem, TemplateProperty, TemplateSpot,
};
use cad_protocol::methods::property as pp;
use cad_words::ui::app_templates as words;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

/// The core properties a template may make required or start, as their
/// rows name them, in the order a template keeps them.
pub const CORE_ROWS: [(&str, cad_words::Msg); 2] = [
    ("part_number", words::PART_NUMBER),
    ("description", words::DESCRIPTION),
];

/// Said when a change to one of the organisation's templates is not an
/// admin's.
pub const READ_ONLY: cad_words::Msg = words::ONLY_AN_ADMIN_CAN_CHANGE_THE;

/// What a template sets a core property to: required or not, what it
/// starts as. Neither, and the template does not list it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreSetting {
    pub required: bool,
    pub starts: String,
}

/// A template as the dialog edits it: its core
/// properties' settings apart from its own properties, so one of its own is
/// never taken for a core one by its name while it is typed. A [`Template`]
/// keeps them in one list, the core ones first ([`Draft::template`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub from: Option<TemplateFrom>,
    /// Part number's and Description's, in [`CORE_ROWS`]' order.
    pub core: [CoreSetting; 2],
    /// Its own, in its order.
    pub properties: Vec<TemplateProperty>,
}

impl Draft {
    /// A template as the dialog edits it: the core ones it lists first,
    /// each once, are its core settings; the rest are its own.
    pub fn of(t: &Template) -> Draft {
        let mut core: [CoreSetting; 2] = Default::default();
        let mut seen = [false; 2];
        let mut properties = vec![];
        let mut leading = true;
        for p in &t.properties {
            let at = p
                .key()
                .and_then(|k| CORE_ROWS.iter().position(|(c, _)| *c == k));
            match at {
                Some(i) if leading && !seen[i] => {
                    seen[i] = true;
                    core[i] = CoreSetting {
                        required: p.required,
                        starts: p.starts.clone(),
                    };
                }
                _ => {
                    leading = false;
                    properties.push(p.clone());
                }
            }
        }
        Draft {
            name: t.name.clone(),
            from: t.from.clone(),
            core,
            properties,
        }
    }

    /// As a template keeps it: the core ones it sets first, then its own.
    pub fn template(&self) -> Template {
        let mut properties: Vec<TemplateProperty> = CORE_ROWS
            .iter()
            .zip(&self.core)
            .filter(|(_, c)| c.required || !c.starts.trim().is_empty())
            .map(|((_, name), c)| TemplateProperty {
                name: name.english().into(),
                kind: Kind::Text,
                required: c.required,
                starts: c.starts.clone(),
            })
            .collect();
        properties.extend(self.properties.iter().cloned());
        Template {
            name: self.name.clone(),
            from: self.from.clone(),
            properties,
        }
    }

    /// The organisation's: its id and the revision it was
    /// read at, 0 for one not saved yet.
    pub fn shared(&self) -> Option<(&str, u32)> {
        match &self.from {
            Some(TemplateFrom::Shared { id, revision }) => Some((id, *revision)),
            _ => None,
        }
    }

    /// Its id, the library's or the PDM's.
    pub fn key(&self) -> Option<&str> {
        match &self.from {
            Some(TemplateFrom::Library { id }) | Some(TemplateFrom::Shared { id, .. }) => Some(id),
            None => None,
        }
    }

    /// Its name as the list shows it.
    pub fn label(&self) -> String {
        match self.name.trim() {
            "" => words::UNNAMED_TEMPLATE.text().into(),
            n => n.to_owned(),
        }
    }

    /// What [`Template::problems`] says of it, each at its own property's
    /// place; and one of its own named as a core one is said to be one.
    pub fn problems(&self) -> Vec<TemplateProblem> {
        let t = self.template();
        let set = t.properties.len() - self.properties.len();
        let own = |i: usize| i.checked_sub(set);
        let mut out: Vec<TemplateProblem> = t
            .problems()
            .into_iter()
            .filter_map(|mut p| {
                p.spot = match p.spot {
                    TemplateSpot::Name => TemplateSpot::Name,
                    TemplateSpot::PropertyName(i) => TemplateSpot::PropertyName(own(i)?),
                    TemplateSpot::Choices(i) => TemplateSpot::Choices(own(i)?),
                    TemplateSpot::Starts(i) => TemplateSpot::Starts(own(i)?),
                };
                Some(p)
            })
            .collect();
        for (i, p) in self.properties.iter().enumerate() {
            let core = p
                .key()
                .and_then(|k| CORE_ROWS.iter().find(|(c, _)| *c == k));
            if let Some((_, name)) = core {
                out.retain(|x| x.spot != TemplateSpot::PropertyName(i));
                out.push(TemplateProblem {
                    spot: TemplateSpot::PropertyName(i),
                    text: words::name_is_a_core_property_it(*name),
                });
            }
        }
        out
    }
}

/// A property's name as its row shows it.
pub fn property_label(p: &TemplateProperty) -> String {
    match p.name.trim() {
        "" => words::UNNAMED_PROPERTY.text().into(),
        n => n.to_owned(),
    }
}

/// What the inspector at the right edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplatePick {
    /// A core property, by its place in [`CORE_ROWS`].
    Core(usize),
    /// One of the template's own, by its place.
    Property(usize),
}

/// What is typed in the dialog. Property places are among the template's
/// own ([`Draft::properties`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateField {
    /// The template's name.
    Name,
    /// A property's name.
    Property(usize),
    /// What a Text or a Number starts as.
    Starts(usize),
    /// A Number's unit.
    Unit(usize),
    /// One of a Choice's list: the property, the choice's place.
    Choice(usize, usize),
    /// What a core property starts as, by its place in [`CORE_ROWS`].
    CoreStarts(usize),
}

/// The Property Templates dialog.
#[derive(Clone, Debug)]
pub struct TemplatesDialog {
    /// The templates as they are being edited: the organisation's first
    /// (each `from` the PDM at the revision read, 0 for a new one), then
    /// the library's, in order; a new one of the library's has no id until
    /// Save.
    pub list: Vec<Draft>,
    /// Each of `list` as the dialog opened on it, beside it; none for one
    /// made here. What tells a template changed.
    pub was: Vec<Option<Draft>>,
    /// The names of the templates deleted here that were kept before.
    pub deleted: Vec<String>,
    /// The one showing; none with no templates.
    pub selected: Option<usize>,
    /// What the inspector edits; none, and it says to click one.
    pub picked: Option<TemplatePick>,
    pub typing: Option<(TemplateField, TextField)>,
    /// Why Save was refused by what is outside the dialog (the library,
    /// the PDM); the dialog's own problems are [`Self::problems`].
    pub error: Option<cad_words::Text>,
    /// Where the field typed in was drawn, so a click in it is not a click
    /// away.
    pub edit_box: Rc<Cell<Option<[f32; 4]>>>,
    /// The fields as drawn, for Tab (`tab_order`).
    pub tab_order: crate::tab_order::TabOrder<TemplateField>,
}

impl TemplatesDialog {
    pub fn template(&self) -> Option<&Draft> {
        self.list.get(self.selected?)
    }

    fn template_mut(&mut self) -> Option<&mut Draft> {
        let i = self.selected?;
        self.list.get_mut(i)
    }

    /// Whether `field` is the one typed in.
    pub fn typing_in(&self, field: &TemplateField) -> Option<&TextField> {
        self.typing
            .as_ref()
            .filter(|(f, _)| f == field)
            .map(|(_, t)| t)
    }

    /// Whether template `i` is not as the dialog opened on it.
    pub fn changed(&self, i: usize) -> bool {
        self.was
            .get(i)
            .is_none_or(|w| w.as_ref() != self.list.get(i))
    }

    /// Template `i`'s problems: its own, and a name another of its kind
    /// (the organisation's, or My templates) has before it.
    pub fn problems_of(&self, i: usize) -> Vec<TemplateProblem> {
        let Some(d) = self.list.get(i) else {
            return vec![];
        };
        let mut out = d.problems();
        let name = d.name.trim();
        let twice = !name.is_empty()
            && self.list[..i].iter().any(|o| {
                o.shared().is_some() == d.shared().is_some()
                    && o.name.trim().eq_ignore_ascii_case(name)
            });
        if twice {
            out.insert(
                0,
                TemplateProblem {
                    spot: TemplateSpot::Name,
                    text: words::there_is_a_template_called_name(&name),
                },
            );
        }
        out
    }

    /// Every template's problems, by template: Save waits for them.
    pub fn problems(&self) -> Vec<(usize, TemplateProblem)> {
        (0..self.list.len())
            .flat_map(|i| self.problems_of(i).into_iter().map(move |p| (i, p)))
            .collect()
    }

    /// What Save would do, as the footer says it.
    pub fn changes(&self) -> Vec<String> {
        let mut out: Vec<String> = (0..self.list.len())
            .filter(|i| self.changed(*i))
            .map(|i| {
                let d = &self.list[i];
                let kept = self.was.get(i).is_some_and(Option::is_some);
                match (d.shared(), kept) {
                    (Some((_, r)), true) => {
                        words::label_becomes_rev_r(&d.label(), &(r + 1)).to_string()
                    }
                    (Some(_), false) => words::label_is_new_in_imbrex(&d.label()).to_string(),
                    (None, true) => words::label_changed(&d.label()).to_string(),
                    (None, false) => words::label_is_new(&d.label()).to_string(),
                }
            })
            .collect();
        out.extend(
            self.deleted
                .iter()
                .map(|n| words::n_is_deleted(&n).to_string()),
        );
        out
    }

    /// Save, or for one of the organisation's changed alone, "Save as Rev
    /// 4".
    pub fn save_label(&self) -> String {
        let changed: Vec<usize> = (0..self.list.len()).filter(|i| self.changed(*i)).collect();
        if let ([i], true) = (changed.as_slice(), self.deleted.is_empty())
            && let Some((_, r)) = self.list[*i].shared()
        {
            let kept = self.was.get(*i).is_some_and(Option::is_some);
            return words::save_as_rev_else(&(if kept { r + 1 } else { 1 })).to_string();
        }
        words::SAVE.text().into()
    }
}

/// What the inspector shows of a template first: its first property of
/// its own, else nothing (it says to click one).
fn first_pick(d: &Draft) -> Option<TemplatePick> {
    (!d.properties.is_empty()).then_some(TemplatePick::Property(0))
}

/// A core property's place in [`CORE_ROWS`] by its key.
fn core_at(key: &str) -> Result<usize, cad_words::Text> {
    CORE_ROWS
        .iter()
        .position(|(k, _)| *k == key)
        .ok_or_else(|| words::WHICH_PROPERTY.into())
}

/// A property made `kind`: what it starts as kept where it fits, a
/// Number's unit and a Choice's list kept from before. What is typed next:
/// a Number's unit, or a Choice's first entry while it has none.
fn set_kind(
    p: &mut TemplateProperty,
    i: usize,
    kind: &str,
) -> Result<Option<TemplateField>, cad_words::Text> {
    let then = match kind {
        "text" => {
            if p.kind == Kind::YesNo && !p.starts.is_empty() {
                // a value kept in the template: English whatever language shows
                p.starts = if p.starts == "yes" {
                    words::YES
                } else {
                    words::NO
                }
                .english()
                .into();
            }
            p.kind = Kind::Text;
            None
        }
        "yes_no" => {
            p.kind = Kind::YesNo;
            p.starts = Kind::YesNo.check("", &p.starts).unwrap_or_default();
            None
        }
        "number" => {
            if !matches!(p.kind, Kind::Number { .. }) {
                p.kind = Kind::Number {
                    unit: String::new(),
                };
            }
            p.starts = p.kind.check("", &p.starts).unwrap_or_default();
            Some(TemplateField::Unit(i))
        }
        "choice" => {
            if !matches!(p.kind, Kind::Choice { .. }) {
                let seed = p.starts.trim().to_owned();
                p.kind = Kind::Choice {
                    choices: (!seed.is_empty()).then_some(seed).into_iter().collect(),
                };
            }
            let mut then = None;
            if let Kind::Choice { choices } = &mut p.kind {
                if !choices.contains(&p.starts) {
                    p.starts.clear();
                }
                if choices.is_empty() {
                    choices.push(String::new());
                    then = Some(TemplateField::Choice(i, 0));
                }
            }
            then
        }
        _ => return Err(words::WHICH_KIND.into()),
    };
    Ok(then)
}

/// A Choice's entry `n` made `text`: one emptied goes, and what the
/// property starts as follows its choice.
fn set_choice(p: &mut TemplateProperty, n: usize, text: String) {
    let Kind::Choice { choices } = &mut p.kind else {
        return;
    };
    let Some(old) = choices.get(n).cloned() else {
        return;
    };
    let was_start = !old.is_empty() && p.starts == old;
    if text.is_empty() {
        choices.remove(n);
        if was_start {
            p.starts.clear();
        }
    } else {
        if was_start {
            p.starts = text.clone();
        }
        choices[n] = text;
    }
}

/// One of the organisation's templates as a model takes it: its copy says
/// which revision.
pub fn from_shared(t: &pdm_protocol::SharedPropertyTemplate) -> Template {
    Template {
        name: t.body.name.clone(),
        from: Some(TemplateFrom::Shared {
            id: t.id.0.to_string(),
            revision: t.revision,
        }),
        properties: t
            .body
            .properties
            .iter()
            .map(|p| TemplateProperty {
                name: p.name.clone(),
                kind: serde_json::from_value(p.kind.clone()).unwrap_or_default(),
                required: p.required,
                starts: p.starts.clone(),
            })
            .collect(),
    }
}

/// A template as the PDM keeps one.
pub fn body_of(t: &Template) -> pdm_protocol::PropertyTemplateBody {
    pdm_protocol::PropertyTemplateBody {
        name: t.name.clone(),
        properties: t
            .properties
            .iter()
            .map(|p| pdm_protocol::TemplatePropertyDef {
                name: p.name.clone(),
                kind: serde_json::to_value(&p.kind).unwrap_or_default(),
                required: p.required,
                starts: p.starts.clone(),
            })
            .collect(),
    }
}

/// Whether a template is the organisation's: its id and the revision it was
/// read at (0: new, not saved yet).
pub fn shared_of(t: &Template) -> Option<(&str, u32)> {
    match &t.from {
        Some(TemplateFrom::Shared { id, revision }) => Some((id, *revision)),
        _ => None,
    }
}

/// A template's id, the library's or the PDM's.
pub fn template_key(t: &Template) -> Option<&str> {
    template_id(t).or_else(|| shared_of(t).map(|(id, _)| id))
}

/// A name no template of `list` has: `base`, else `base 2`, `base 3`...
fn free_name(list: &[Template], base: &str) -> String {
    let taken = |n: &str| list.iter().any(|t| t.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.into();
    }
    (2..)
        .map(|k| format!("{base} {k}"))
        .find(|n| !taken(n))
        .expect("there is always a free name")
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn index_arg(args: &Value) -> Option<usize> {
    args.get("index")
        .and_then(Value::as_u64)
        .map(|i| i as usize)
}

impl AppState {
    /// The templates' commands; `None` for anything else.
    pub(crate) fn property_template_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // the model's: {"id"} a library template's, {"shared"} the
            // organisation's, {"name"} either (scripts)
            "property.use_template" => self.use_template(args),
            "property.update_template" => self.update_template(),
            "property.remove_template" => self.remove_template(),
            // {"id"?}: the dialog, at that template
            "property.templates" => {
                self.open_templates(str_arg(args, "id"));
                Ok(())
            }
            _ if id.starts_with("property_template.") => self.templates_dialog_command(id, args),
            _ => return None,
        };
        Some(r)
    }

    /// The model's template as the library has it now, where that differs
    /// from its copy: what Update would apply.
    pub fn template_update(&self) -> Option<Template> {
        let d = self.active()?;
        let copy = d.property_template()?;
        // the organisation's: a newer revision in the PDM
        if let Some((id, revision)) = shared_of(copy) {
            let now = self
                .pdm
                .property_templates
                .iter()
                .find(|t| t.id.0.to_string() == id)?;
            return (now.revision > revision).then(|| from_shared(now));
        }
        let id = template_id(copy)?;
        let now = self.library.property_template(id)?;
        (!now.same_as(copy)).then(|| now.clone())
    }

    fn send_template(&mut self, template: Option<Template>) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let doc = self.propertied(true)?;
        let (what, job): (
            cad_words::Msg,
            Box<dyn FnOnce(&cad_kernel::KernelClient) -> _ + Send>,
        ) = match template {
            Some(template) => {
                let p = pp::UseTemplateParams { doc, template };
                (
                    words::USE_TEMPLATE,
                    Box::new(move |k| block(k.property_use_template(p))),
                )
            }
            None => {
                let p = pp::DocParams { doc };
                (
                    words::REMOVE_TEMPLATE,
                    Box::new(move |k| block(k.property_remove_template(p))),
                )
            }
        };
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
        Ok(())
    }

    fn use_template(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // the organisation's, at its latest revision
        if let Some(id) = str_arg(args, "shared") {
            let t = self
                .pdm
                .property_templates
                .iter()
                .find(|t| t.id.0.to_string() == id)
                .map(from_shared)
                .ok_or(cad_words::Text::from(words::THAT_TEMPLATE_IS_NO_LONGER_IN))?;
            return self.send_template(Some(t));
        }
        // scripts: by name, the organisation's first
        if let Some(name) = str_arg(args, "name") {
            let t = self
                .pdm
                .property_templates
                .iter()
                .find(|t| t.body.name.eq_ignore_ascii_case(name))
                .map(from_shared)
                .or_else(|| {
                    self.library
                        .property_templates
                        .iter()
                        .find(|t| t.name.eq_ignore_ascii_case(name))
                        .cloned()
                })
                .ok_or_else(|| words::no_template_is_called_name(&name))?;
            return self.send_template(Some(t));
        }
        let id = str_arg(args, "id").ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
        let t = self
            .library
            .property_template(id)
            .cloned()
            .ok_or(cad_words::Text::from(
                words::THAT_TEMPLATE_IS_NO_LONGER_IN_2,
            ))?;
        self.send_template(Some(t))
    }

    fn update_template(&mut self) -> Result<(), cad_words::Text> {
        let t = self
            .template_update()
            .ok_or(cad_words::Text::from(words::THE_TEMPLATE_IS_AS_THE_MODEL))?;
        self.send_template(Some(t))
    }

    fn remove_template(&mut self) -> Result<(), cad_words::Text> {
        if self.active().and_then(|d| d.property_template()).is_none() {
            return Err(words::THE_MODEL_USES_NO_TEMPLATE.into());
        }
        self.send_template(None)
    }

    /// The Property Templates dialog opens on a copy of My templates, at
    /// template `id`, else the one the model uses, else the first.
    pub(crate) fn open_templates(&mut self, id: Option<&str>) {
        self.commit_typing();
        // the organisation's first, while signed in, then My templates
        let mut list: Vec<Draft> = self
            .pdm
            .property_templates
            .iter()
            .map(|t| Draft::of(&from_shared(t)))
            .collect();
        list.extend(self.library.property_templates.iter().map(Draft::of));
        let used = self
            .active()
            .and_then(|d| d.property_template())
            .and_then(template_key)
            .map(str::to_owned);
        let want = id.map(str::to_owned).or(used);
        let selected = want
            .and_then(|w| list.iter().position(|t| t.key() == Some(w.as_str())))
            .or((!list.is_empty()).then_some(0));
        let picked = selected.and_then(|i| first_pick(&list[i]));
        self.property_templates = Some(TemplatesDialog {
            was: list.iter().cloned().map(Some).collect(),
            list,
            deleted: vec![],
            selected,
            picked,
            typing: None,
            error: None,
            edit_box: Default::default(),
            tab_order: Default::default(),
        });
    }

    fn templates_dialog_command(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        match id {
            "property_template.cancel" => {
                self.property_templates = None;
                return Ok(());
            }
            "property_template.save" => return self.save_templates(),
            "property_template.edit" => return self.template_edit(args),
            _ => {}
        }
        // what is typed is kept first, as a click away keeps it
        self.commit_template_typing();
        let admin = self.pdm.org_admin();
        let Some(dlg) = self.property_templates.as_mut() else {
            return Err(words::OPEN_PROPERTY_TEMPLATES_FIRST.into());
        };
        dlg.error = None;
        // the organisation's are changed by an admin's hand alone
        let looks = matches!(
            id,
            "property_template.select"
                | "property_template.pick"
                | "property_template.new"
                | "property_template.duplicate"
        );
        if !looks && !admin && dlg.template().is_some_and(|t| t.shared().is_some()) {
            return Err(READ_ONLY.into());
        }
        match id {
            // {"index"}
            "property_template.select" => {
                let i = index_arg(args)
                    .filter(|i| *i < dlg.list.len())
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                dlg.selected = Some(i);
                dlg.picked = first_pick(&dlg.list[i]);
            }
            // {"index"} one of its own, {"core": key} a core one; with
            // {"template"}, of that template (a problem in the footer)
            "property_template.pick" => {
                if let Some(ti) = args.get("template").and_then(Value::as_u64) {
                    let ti = ti as usize;
                    if ti >= dlg.list.len() {
                        return Err(words::WHICH_TEMPLATE.into());
                    }
                    dlg.selected = Some(ti);
                }
                let t = dlg
                    .template()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                dlg.picked = match (str_arg(args, "core"), index_arg(args)) {
                    (Some(key), _) => Some(TemplatePick::Core(core_at(key)?)),
                    (None, Some(i)) if i < t.properties.len() => Some(TemplatePick::Property(i)),
                    (None, None) => None,
                    _ => return Err(words::WHICH_PROPERTY.into()),
                };
            }
            // {"shared": true}: the organisation's (an admin's), else My
            // templates'; no name until one is typed
            "property_template.new" => {
                let shared = args.get("shared").and_then(Value::as_bool).unwrap_or(false);
                if shared && !admin {
                    return Err(words::ONLY_AN_ADMIN_MAKES_THE_ORGANISATIONS.into());
                }
                let d = Draft {
                    name: String::new(),
                    from: shared.then(|| TemplateFrom::Shared {
                        id: pdm_protocol::PropertyTemplateId::new().0.to_string(),
                        revision: 0,
                    }),
                    core: Default::default(),
                    properties: vec![],
                };
                // the organisation's go after theirs, My templates' last
                let at = if shared {
                    dlg.list.iter().take_while(|t| t.shared().is_some()).count()
                } else {
                    dlg.list.len()
                };
                dlg.list.insert(at, d);
                dlg.was.insert(at, None);
                dlg.selected = Some(at);
                dlg.picked = None;
                dlg.typing = Some((TemplateField::Name, TextField::new(String::new(), false)));
            }
            // a copy into My templates, the organisation's too
            "property_template.duplicate" => {
                let t = dlg
                    .template()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?
                    .clone();
                let names: Vec<Template> = dlg
                    .list
                    .iter()
                    .filter(|x| x.shared().is_none())
                    .map(Draft::template)
                    .collect();
                let copy = Draft {
                    name: free_name(&names, &format!("{} copy", t.label())),
                    from: None,
                    ..t
                };
                let picked = first_pick(&copy);
                dlg.list.push(copy);
                dlg.was.push(None);
                dlg.selected = Some(dlg.list.len() - 1);
                dlg.picked = picked;
            }
            "property_template.delete" => {
                let i = dlg
                    .selected
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                let d = dlg.list.remove(i);
                if dlg.was.remove(i).is_some() {
                    dlg.deleted.push(d.label());
                }
                dlg.selected = (!dlg.list.is_empty()).then(|| i.min(dlg.list.len() - 1));
                dlg.picked = dlg.selected.and_then(|i| first_pick(&dlg.list[i]));
            }
            // {"index"} or {"core": key}
            "property_template.required" => {
                let pick = pick_arg(dlg, args)?;
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                match pick {
                    TemplatePick::Core(c) => t.core[c].required = !t.core[c].required,
                    TemplatePick::Property(i) => {
                        let p = t
                            .properties
                            .get_mut(i)
                            .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))?;
                        p.required = !p.required;
                    }
                }
            }
            // {"index", "kind": "text" | "number" | "choice" | "yes_no"}
            "property_template.kind" => {
                let i = own_arg(dlg, args)?;
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                let p = t
                    .properties
                    .get_mut(i)
                    .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))?;
                let then = set_kind(p, i, str_arg(args, "kind").unwrap_or_default())?;
                let text = match (&then, &p.kind) {
                    (Some(TemplateField::Unit(_)), Kind::Number { unit }) => unit.clone(),
                    _ => String::new(),
                };
                dlg.picked = Some(TemplatePick::Property(i));
                if let Some(field) = then {
                    dlg.typing = Some((field, TextField::new(text, true)));
                }
            }
            // a row with no name, picked, its name typed in: it stays
            // whatever is clicked next, Save waiting for its name
            "property_template.add_property" => {
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::MAKE_OR_PICK_A_TEMPLATE_FIRST))?;
                t.properties.push(TemplateProperty::default());
                let i = t.properties.len() - 1;
                dlg.picked = Some(TemplatePick::Property(i));
                dlg.typing = Some((
                    TemplateField::Property(i),
                    TextField::new(String::new(), false),
                ));
            }
            // {"index", "by": -1 | 1}
            "property_template.move" => {
                let i = own_arg(dlg, args)?;
                let by = args.get("by").and_then(Value::as_i64).unwrap_or(1);
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                let to = i as i64 + by;
                if to < 0 || to as usize >= t.properties.len() {
                    return Ok(());
                }
                t.properties.swap(i, to as usize);
                dlg.picked = Some(TemplatePick::Property(to as usize));
            }
            // {"from", "to"}: a row dragged to another's place
            "property_template.drop" => {
                let at = |k: &str| args.get(k).and_then(Value::as_u64).map(|i| i as usize);
                let (Some(from), Some(to)) = (at("from"), at("to")) else {
                    return Err(words::WHICH_PROPERTY.into());
                };
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                if from >= t.properties.len() || to >= t.properties.len() {
                    return Err(words::WHICH_PROPERTY.into());
                }
                let p = t.properties.remove(from);
                t.properties.insert(to, p);
                dlg.picked = Some(TemplatePick::Property(to));
            }
            "property_template.delete_property" => {
                let i = own_arg(dlg, args)?;
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                if i >= t.properties.len() {
                    return Err(words::WHICH_PROPERTY.into());
                }
                t.properties.remove(i);
                let left = t.properties.len();
                dlg.picked = (left > 0).then(|| TemplatePick::Property(i.min(left - 1)));
            }
            // {"index"}: a Choice's next entry, typed in
            "property_template.add_choice" => {
                let i = own_arg(dlg, args)?;
                let at = match dlg
                    .template()
                    .and_then(|t| t.properties.get(i))
                    .map(|p| &p.kind)
                {
                    Some(Kind::Choice { choices }) => choices.len(),
                    _ => return Err(words::ONLY_A_CHOICE_HAS_A_LIST.into()),
                };
                insert_choice(dlg, i, at);
            }
            // {"index", "choice"}
            "property_template.remove_choice" => {
                let i = own_arg(dlg, args)?;
                let n = args
                    .get("choice")
                    .and_then(Value::as_u64)
                    .ok_or(cad_words::Text::from(words::WHICH_CHOICE))?
                    as usize;
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                let p = t
                    .properties
                    .get_mut(i)
                    .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))?;
                set_choice(p, n, String::new());
            }
            // {"index" | "core", "value"}: what it starts as, picked (a
            // Choice's, a Yes or No's)
            "property_template.starts" => {
                let pick = pick_arg(dlg, args)?;
                let value = str_arg(args, "value").unwrap_or_default().to_owned();
                let t = dlg
                    .template_mut()
                    .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
                match pick {
                    TemplatePick::Core(c) => t.core[c].starts = value,
                    TemplatePick::Property(i) => {
                        let p = t
                            .properties
                            .get_mut(i)
                            .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))?;
                        p.starts = if value.is_empty() {
                            value
                        } else {
                            p.kind.check(&property_label(p), &value).map_err(|e| e.0)?
                        };
                    }
                }
            }
            other => return Err(words::other_is_not_a_template_command(&other)),
        }
        Ok(())
    }

    /// `property_template.edit` `{"field": "name" | "property" | "starts" |
    /// "unit" | "choice", "index"?, "choice"?, "core"?}`: typing starts
    /// there, what was typed elsewhere kept first; what is typed in is
    /// what the inspector shows.
    fn template_edit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let index = index_arg(args);
        let field = match (str_arg(args, "field"), str_arg(args, "core"), index) {
            (Some("name"), _, _) => TemplateField::Name,
            (Some("starts"), Some(key), _) => TemplateField::CoreStarts(core_at(key)?),
            (Some("property"), _, Some(i)) => TemplateField::Property(i),
            (Some("starts"), _, Some(i)) => TemplateField::Starts(i),
            (Some("unit"), _, Some(i)) => TemplateField::Unit(i),
            (Some("choice"), _, Some(i)) => TemplateField::Choice(
                i,
                args.get("choice")
                    .and_then(Value::as_u64)
                    .ok_or(cad_words::Text::from(words::WHICH_CHOICE))? as usize,
            ),
            _ => return Err(words::WHICH_FIELD.into()),
        };
        let admin = self.pdm.org_admin();
        let open = self
            .property_templates
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_PROPERTY_TEMPLATES_FIRST))?;
        if !admin && open.template().is_some_and(|t| t.shared().is_some()) {
            return Err(READ_ONLY.into());
        }
        if open.typing.as_ref().is_some_and(|(f, _)| *f == field) {
            return Ok(());
        }
        self.commit_template_typing();
        let dlg = self
            .property_templates
            .as_mut()
            .ok_or(cad_words::Text::from(words::OPEN_PROPERTY_TEMPLATES_FIRST))?;
        let t = dlg
            .template()
            .ok_or(cad_words::Text::from(words::WHICH_TEMPLATE))?;
        let of = |i: usize| {
            t.properties
                .get(i)
                .ok_or(cad_words::Text::from(words::WHICH_PROPERTY))
        };
        let text = match &field {
            TemplateField::Name => t.name.clone(),
            TemplateField::Property(i) => of(*i)?.name.clone(),
            TemplateField::Starts(i) => of(*i)?.starts.clone(),
            TemplateField::Unit(i) => match &of(*i)?.kind {
                Kind::Number { unit } => unit.clone(),
                _ => return Err(words::ONLY_A_NUMBER_HAS_A_UNIT.into()),
            },
            TemplateField::Choice(i, n) => match &of(*i)?.kind {
                Kind::Choice { choices } => choices
                    .get(*n)
                    .cloned()
                    .ok_or(cad_words::Text::from(words::WHICH_CHOICE))?,
                _ => return Err(words::ONLY_A_CHOICE_HAS_A_LIST.into()),
            },
            TemplateField::CoreStarts(c) => t.core[*c].starts.clone(),
        };
        let number = match field {
            TemplateField::Starts(i) => matches!(of(i)?.kind, Kind::Number { .. }),
            _ => false,
        };
        dlg.picked = match field {
            TemplateField::Name => dlg.picked,
            TemplateField::Property(i)
            | TemplateField::Starts(i)
            | TemplateField::Unit(i)
            | TemplateField::Choice(i, _) => Some(TemplatePick::Property(i)),
            TemplateField::CoreStarts(c) => Some(TemplatePick::Core(c)),
        };
        dlg.typing = Some((
            field,
            match number {
                true => TextField::number(text, true),
                false => TextField::new(text, true),
            },
        ));
        Ok(())
    }

    /// What is typed in the dialog kept as it is typed, never refused: a
    /// name left empty, a start not of its kind, are problems said where
    /// they are, Save waiting for them. An emptied Choice entry goes.
    /// Whether anything was being typed.
    pub(crate) fn commit_template_typing(&mut self) -> bool {
        let Some(dlg) = self.property_templates.as_mut() else {
            return false;
        };
        let Some((field, buf)) = dlg.typing.take() else {
            return false;
        };
        let text = buf.text.trim().to_owned();
        let Some(t) = dlg.template_mut() else {
            return true;
        };
        match field {
            TemplateField::Name => t.name = text,
            TemplateField::CoreStarts(c) => t.core[c].starts = text,
            TemplateField::Property(i)
            | TemplateField::Starts(i)
            | TemplateField::Unit(i)
            | TemplateField::Choice(i, _) => {
                let Some(p) = t.properties.get_mut(i) else {
                    return true;
                };
                match field {
                    TemplateField::Property(_) => p.name = text,
                    TemplateField::Starts(_) => p.starts = text,
                    TemplateField::Unit(_) => {
                        if let Kind::Number { unit } = &mut p.kind {
                            *unit = text;
                        }
                    }
                    TemplateField::Choice(_, n) => set_choice(p, n, text),
                    _ => {}
                }
            }
        }
        true
    }

    /// Save: My templates as the dialog has them, into the library, and the
    /// organisation's changed, each as its next revision; the dialog
    /// closes. While there are problems it waits, saying how many.
    fn save_templates(&mut self) -> Result<(), cad_words::Text> {
        self.commit_template_typing();
        let Some(dlg) = self.property_templates.as_mut() else {
            return Ok(());
        };
        let problems = dlg.problems().len();
        if problems > 0 {
            return Err(match problems {
                n => words::fix_n_problems_to_save(&n),
            });
        }
        let mine: Vec<Template> = dlg
            .list
            .iter()
            .filter(|t| t.shared().is_none())
            .map(Draft::template)
            .collect();
        let mut lib = (*self.library).clone();
        if let Err(why) = lib.keep_property_templates(&mine) {
            dlg.error = Some(why.clone().into());
            return Err(why.into());
        }
        let mut sends = vec![];
        for d in dlg.list.iter().filter(|t| t.shared().is_some()) {
            let t = d.template();
            let (id, revision) = d.shared().expect("filtered");
            let was = self
                .pdm
                .property_templates
                .iter()
                .find(|x| x.id.0.to_string() == id);
            if was.is_some_and(|w| from_shared(w).same_as(&t)) {
                continue;
            }
            let tidy = match t.tidied() {
                Ok(tidy) => tidy,
                Err(e) => {
                    dlg.error = Some(e.0.clone());
                    return Err(e.0);
                }
            };
            let id =
                uuid::Uuid::parse_str(id).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
            sends.push(pdm_protocol::SavePropertyTemplate {
                id: pdm_protocol::PropertyTemplateId(id),
                based_on: (revision > 0).then_some(revision),
                body: body_of(&tidy),
            });
        }
        // what is gone from the organisation's list: deleted there
        let gone: Vec<pdm_protocol::PropertyTemplateId> = self
            .pdm
            .property_templates
            .iter()
            .filter(|x| {
                !dlg.list
                    .iter()
                    .any(|t| t.shared().is_some_and(|(id, _)| id == x.id.0.to_string()))
            })
            .map(|x| x.id)
            .collect();
        if (!sends.is_empty() || !gone.is_empty()) && self.pdm.worker.is_none() {
            let why = cad_words::Text::from(words::SIGN_IN_TO_IMBREX_TO_SAVE);
            if let Some(dlg) = self.property_templates.as_mut() {
                dlg.error = Some(why.clone());
            }
            return Err(why);
        }
        self.property_templates = None;
        self.set_library(lib);
        for p in sends {
            self.share_property_template(p);
        }
        for t in gone {
            self.forget_shared_template(t);
        }
        Ok(())
    }

    /// One of the organisation's templates to the PDM, as its next
    /// revision; the list follows the answer.
    fn share_property_template(&mut self, p: pdm_protocol::SavePropertyTemplate) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::SavePropertyTemplateMethod>(&p)
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(saved) => {
                            let org = s.pdm.org_name().unwrap_or(pdm!()).to_owned();
                            s.say_status(
                                words::name_is_revision_revision_in_org(
                                    &saved.body.name,
                                    &org,
                                    &saved.revision,
                                ),
                                false,
                            );
                            let list = &mut s.pdm.property_templates;
                            match list.iter_mut().find(|t| t.id == saved.id) {
                                Some(t) => *t = saved,
                                None => list.push(saved),
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
    }

    fn forget_shared_template(&mut self, template: pdm_protocol::PropertyTemplateId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::DeletePropertyTemplate>(
                            &pdm_protocol::OnPropertyTemplate { template },
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => s.pdm.property_templates.retain(|t| t.id != template),
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |s| s.say_status(s.pdm.away(), true),
        );
    }

    /// What the organisation's templates are now.
    pub(crate) fn pdm_load_property_templates(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::ListPropertyTemplates>(
                            &pdm_protocol::methods::NoParams {},
                        )
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => s.pdm.property_templates = list,
                        Err(e) => s.pdm_failed(e),
                    }) as crate::pdm_worker::Apply
                })
            },
            |_| {},
        );
    }

    /// A key while the dialog is up: what is typed takes it (Enter and Tab
    /// keep it, Enter in a Choice's entry going on to the next one, Tab to
    /// the next field and Shift-Tab to the one before, Esc drops it); else
    /// Esc is Cancel and Enter Save. `None`: no dialog.
    pub(crate) fn templates_key(
        &mut self,
        key: &str,
        ch: Option<char>,
        chord: &str,
    ) -> Option<bool> {
        let dlg = self.property_templates.as_mut()?;
        if let Some((field, buf)) = dlg.typing.as_mut() {
            match key {
                "enter" | "tab" => {
                    let next = match field {
                        TemplateField::Choice(i, n)
                            if key == "enter" && !buf.text.trim().is_empty() =>
                        {
                            Some((*i, *n + 1))
                        }
                        _ => None,
                    };
                    let on = (key == "tab")
                        .then(|| dlg.tab_order.next(field, chord.contains("shift")))
                        .flatten();
                    self.commit_template_typing();
                    if let (Some((i, at)), Some(dlg)) = (next, self.property_templates.as_mut()) {
                        insert_choice(dlg, i, at);
                    }
                    if let Some((cmd, args)) = on {
                        // it opens with all of it selected. A choice left
                        // empty goes as it is left, so the last one may be
                        // gone: no field opens then, and nothing is wrong
                        let _ = self.run_result(cmd, args);
                        self.field_presses.show_opened();
                    }
                }
                "escape" => {
                    let field = field.clone();
                    dlg.typing = None;
                    // a Choice's entry made and left empty goes with its field
                    if let TemplateField::Choice(i, n) = field
                        && let Some(p) = dlg.template_mut().and_then(|t| t.properties.get_mut(i))
                        && let Kind::Choice { choices } = &mut p.kind
                        && choices.get(n).is_some_and(String::is_empty)
                    {
                        choices.remove(n);
                    }
                }
                _ => {
                    buf.key(key, ch, KeyMods::from_chord(chord));
                }
            }
            return Some(true);
        }
        match key {
            "escape" => self.property_templates = None,
            "enter" => {
                if let Err(why) = self.save_templates() {
                    self.say_status(why, true);
                }
            }
            _ => {}
        }
        Some(true)
    }

    /// The Template properties section's menu.
    pub fn open_template_menu(&mut self, at: (f32, f32)) {
        let update = self.template_update().is_some();
        let Some(d) = self.active() else { return };
        let entries =
            crate::menus::property_template(d, &self.library, &self.pdm.property_templates, update);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// The ⋯ beside a template's name in the dialog: Duplicate, and Delete
    /// for one that may be changed here.
    pub fn open_template_more_menu(&mut self, at: (f32, f32)) {
        let admin = self.pdm.org_admin();
        let Some(t) = self.property_templates.as_ref().and_then(|d| d.template()) else {
            return;
        };
        let read_only = t.shared().is_some() && !admin;
        self.menu = Some(crate::menus::OpenMenu::new(
            at,
            crate::menus::template_more(read_only),
        ));
    }

    /// A Choice's Starts as clicked in the dialog: Not set and each of its
    /// list.
    pub fn open_template_starts_menu(&mut self, index: usize, at: (f32, f32)) {
        let Some(p) = self
            .property_templates
            .as_ref()
            .and_then(|d| d.template())
            .and_then(|t| t.properties.get(index))
        else {
            return;
        };
        let Kind::Choice { choices } = &p.kind else {
            return;
        };
        let entries = crate::menus::template_starts(index, choices, &p.starts);
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// A press at window pixel (x, y) while the dialog is up: inside the
    /// field typed in it is the field's; elsewhere it keeps what is typed.
    /// `None`: no dialog.
    pub(crate) fn templates_press(&mut self, x: f32, y: f32) -> Option<bool> {
        let dlg = self.property_templates.as_ref()?;
        if let Some(b) = dlg.edit_box.get()
            && x >= b[0]
            && y >= b[1]
            && x <= b[0] + b[2]
            && y <= b[1] + b[3]
        {
            return Some(false);
        }
        Some(self.commit_template_typing())
    }
}

/// What a command's args name: `{"core": key}` a core property, `{"index"}`
/// one of the template's own; else the one picked.
fn pick_arg(dlg: &TemplatesDialog, args: &Value) -> Result<TemplatePick, cad_words::Text> {
    if let Some(key) = str_arg(args, "core") {
        return Ok(TemplatePick::Core(core_at(key)?));
    }
    if let Some(i) = index_arg(args) {
        return Ok(TemplatePick::Property(i));
    }
    dlg.picked.ok_or_else(|| words::WHICH_PROPERTY.into())
}

/// One of the template's own a command names, else the one picked.
fn own_arg(dlg: &TemplatesDialog, args: &Value) -> Result<usize, cad_words::Text> {
    match pick_arg(dlg, args)? {
        TemplatePick::Property(i) => Ok(i),
        TemplatePick::Core(_) => Err(words::A_CORE_PROPERTY_IS_ALWAYS_TEXT.into()),
    }
}

/// A new entry of property `i`'s Choice list at `at`, typed in.
fn insert_choice(dlg: &mut TemplatesDialog, i: usize, at: usize) {
    let Some(p) = dlg.template_mut().and_then(|t| t.properties.get_mut(i)) else {
        return;
    };
    let Kind::Choice { choices } = &mut p.kind else {
        return;
    };
    let at = at.min(choices.len());
    choices.insert(at, String::new());
    dlg.picked = Some(TemplatePick::Property(i));
    dlg.typing = Some((
        TemplateField::Choice(i, at),
        TextField::new(String::new(), false),
    ));
}

impl crate::app_state::OpenDocument {
    /// The copy of the template the part or assembly uses.
    pub fn property_template(&self) -> Option<&Template> {
        match (&self.state.part, &self.state.assembly) {
            (Some(p), _) => p.property_template.as_ref(),
            (None, Some(a)) => a.property_template.as_ref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use cad_core::properties::Group;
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
        let r = cad_commands::CommandHandler::execute(s, spec, args);
        settle(s);
        r
    }

    fn typed(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
        }
    }

    fn key(s: &mut AppState, k: &str) {
        assert!(s.text_input(k, None, false), "{k}");
        settle(s);
    }

    fn part() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        settle(&mut s);
        run(&mut s, "file.new", Value::Null).unwrap();
        s
    }

    fn groups(s: &AppState) -> Vec<(String, Group)> {
        s.active()
            .unwrap()
            .properties()
            .iter()
            .map(|p| (p.property.key.clone(), p.property.group))
            .collect()
    }

    /// The dialog makes a template of the user's own: New
    /// Template and Add Property start with no name, Save waiting for one;
    /// a row added stays whatever is clicked before it is named; a Choice's
    /// list is typed an entry at a time; Part number required; Save keeps it
    /// in the library, Cancel drops what was done.
    #[test]
    fn a_template_is_made_in_the_dialog_and_kept_in_the_library() {
        let mut s = part();
        run(&mut s, "property.templates", Value::Null).unwrap();
        assert!(s.property_templates.as_ref().unwrap().list.is_empty());
        run(&mut s, "property_template.new", Value::Null).unwrap();
        // no name yet: Save waits, the dialog staying
        assert!(run(&mut s, "property_template.save", Value::Null).is_err());
        assert!(s.property_templates.is_some());
        run(&mut s, "property_template.edit", json!({ "field": "name" })).unwrap();
        typed(&mut s, "Machined");
        key(&mut s, "enter");
        run(
            &mut s,
            "property_template.required",
            json!({ "core": "part_number" }),
        )
        .unwrap();
        // Add Property, then straight to its kind: the row stays, unnamed
        run(&mut s, "property_template.add_property", Value::Null).unwrap();
        run(
            &mut s,
            "property_template.kind",
            json!({ "index": 0, "kind": "choice" }),
        )
        .unwrap();
        let dlg = s.property_templates.as_ref().unwrap();
        assert_eq!(dlg.template().unwrap().properties.len(), 1, "the row stays");
        let spots: Vec<TemplateSpot> = dlg.problems().iter().map(|(_, p)| p.spot).collect();
        assert_eq!(
            spots,
            [TemplateSpot::PropertyName(0), TemplateSpot::Choices(0)],
            "no name, nothing to choose from"
        );
        // the list an entry at a time, Enter going on to the next; the
        // next one, left empty, goes
        typed(&mut s, "Plain");
        key(&mut s, "enter");
        typed(&mut s, "Anodised");
        key(&mut s, "enter");
        key(&mut s, "escape");
        run(
            &mut s,
            "property_template.starts",
            json!({ "index": 0, "value": "plain" }),
        )
        .unwrap();
        run(
            &mut s,
            "property_template.edit",
            json!({ "field": "property", "index": 0 }),
        )
        .unwrap();
        typed(&mut s, "Finish");
        key(&mut s, "enter");
        run(&mut s, "property_template.add_property", Value::Null).unwrap();
        typed(&mut s, "Supplier");
        key(&mut s, "enter");
        let dlg = s.property_templates.as_ref().unwrap();
        assert!(dlg.problems().is_empty(), "{:?}", dlg.problems());
        assert_eq!(dlg.changes(), ["Machined was created"]);
        // a row dragged to the top, and back
        run(
            &mut s,
            "property_template.drop",
            json!({ "from": 1, "to": 0 }),
        )
        .unwrap();
        run(
            &mut s,
            "property_template.drop",
            json!({ "from": 0, "to": 1 }),
        )
        .unwrap();
        // Cancel: nothing kept
        let draft = s.property_templates.clone().unwrap();
        run(&mut s, "property_template.cancel", Value::Null).unwrap();
        assert!(s.library.property_templates.is_empty());
        // again, and Save
        run(&mut s, "property.templates", Value::Null).unwrap();
        s.property_templates = Some(draft);
        run(&mut s, "property_template.save", Value::Null).unwrap();
        assert!(s.property_templates.is_none());
        let kept = &s.library.property_templates[0];
        assert_eq!(kept.name, "Machined");
        let said: Vec<(&str, bool, &str)> = kept
            .properties
            .iter()
            .map(|p| (p.name.as_str(), p.required, p.starts.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("Part number", true, ""),
                ("Finish", false, "Plain"),
                ("Supplier", false, "")
            ]
        );
        assert_eq!(
            kept.properties[1].kind,
            Kind::Choice {
                choices: vec!["Plain".into(), "Anodised".into()]
            }
        );
        assert!(template_id(kept).is_some());
        let kept = kept.clone();
        // opened again, it is as kept and nothing has changed
        run(&mut s, "property.templates", Value::Null).unwrap();
        let dlg = s.property_templates.as_ref().unwrap();
        assert!(dlg.changes().is_empty());
        assert_eq!(dlg.list[0].template(), kept);
    }

    /// A template's core rows are the dialog's core settings and the rest
    /// its own, back as they were; one of its own named as a core one is a
    /// problem said where it is.
    #[test]
    fn a_draft_keeps_the_core_settings_apart() {
        let t = Template {
            name: "Machined".into(),
            from: None,
            properties: vec![
                TemplateProperty {
                    name: "Part number".into(),
                    required: true,
                    ..Default::default()
                },
                TemplateProperty {
                    name: "Finish".into(),
                    ..Default::default()
                },
            ],
        };
        let d = Draft::of(&t);
        assert!(d.core[0].required);
        assert_eq!(d.properties.len(), 1);
        assert_eq!(d.template(), t);
        let mut d = d;
        d.properties.push(TemplateProperty {
            name: "Description".into(),
            ..Default::default()
        });
        let p = d.problems();
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(p[0].spot, TemplateSpot::PropertyName(1));
    }

    /// A model uses a template of the library's: its properties the model's
    /// Template ones, each one undo step; Update follows a change to it in
    /// My templates, values kept; Remove keeps what has a value.
    #[test]
    fn a_model_uses_updates_and_removes_a_template() {
        let mut s = part();
        let mut lib = (*s.library).clone();
        lib.keep_property_templates(&[Template {
            name: "Machined".into(),
            from: None,
            properties: vec![
                TemplateProperty {
                    name: "Part number".into(),
                    required: true,
                    ..Default::default()
                },
                TemplateProperty {
                    name: "Lead time".into(),
                    kind: Kind::Number { unit: "d".into() },
                    starts: "10".into(),
                    ..Default::default()
                },
                TemplateProperty {
                    name: "Supplier".into(),
                    ..Default::default()
                },
            ],
        }])
        .unwrap();
        s.set_library(lib);
        let id = template_id(&s.library.property_templates[0])
            .unwrap()
            .to_owned();
        // the menu offers it
        let menu = crate::menus::property_template(s.active().unwrap(), &s.library, &[], false);
        assert_eq!(crate::menus::labels(&menu)[0], "Machined");
        run(&mut s, "property.use_template", json!({ "id": id })).unwrap();
        assert_eq!(
            groups(&s),
            [
                ("part_number".into(), Group::Core),
                ("description".into(), Group::Core),
                ("lead_time".into(), Group::Template),
                ("supplier".into(), Group::Template),
            ]
        );
        let d = s.active().unwrap();
        assert_eq!(d.state.undo[0], "Use Template");
        assert!(d.properties()[0].property.required, "Part number required");
        assert_eq!(d.properties()[2].shown, "10 d");
        assert!(s.template_update().is_none(), "as My templates has it");
        // a value typed, then the library's changes: Update keeps it
        run(
            &mut s,
            "property.set",
            json!({ "key": "supplier", "value": "Acme" }),
        )
        .unwrap();
        let mut lib = (*s.library).clone();
        let mut list = lib.property_templates.clone();
        list[0].properties.retain(|p| p.name != "Lead time");
        list[0].properties.push(TemplateProperty {
            name: "RoHS".into(),
            kind: Kind::YesNo,
            required: true,
            ..Default::default()
        });
        lib.keep_property_templates(&list).unwrap();
        s.set_library(lib);
        assert!(s.template_update().is_some());
        run(&mut s, "property.update_template", Value::Null).unwrap();
        assert_eq!(
            groups(&s),
            [
                ("part_number".into(), Group::Core),
                ("description".into(), Group::Core),
                ("supplier".into(), Group::Template),
                ("rohs".into(), Group::Template),
                ("lead_time".into(), Group::Model),
            ],
            "Lead time had a value: it stays as the model's own"
        );
        let d = s.active().unwrap();
        assert_eq!(d.properties()[2].property.value, "Acme");
        // removed: Supplier has a value, RoHS none
        run(&mut s, "property.remove_template", Value::Null).unwrap();
        let keys: Vec<String> = groups(&s).into_iter().map(|(k, _)| k).collect();
        assert_eq!(
            keys,
            ["part_number", "description", "supplier", "lead_time"]
        );
        assert!(s.active().unwrap().property_template().is_none());
        assert!(!s.active().unwrap().properties()[0].property.required);
    }

    /// The organisation's templates, against a real
    /// PDM: an admin makes one in the dialog, Save keeps it as revision
    /// 1; a model uses it; the next revision saved, the model is offered
    /// Update, which brings in what it added, values kept.
    #[test]
    fn the_organisations_template_is_saved_as_revisions_and_a_model_updated() {
        let Some(srv) = crate::pdm_tests::server() else {
            return;
        };
        let mut s = srv.app("ada@example.com", "ada-templates");
        use crate::pdm_tests::wait;
        assert!(s.pdm.org_admin());
        run(&mut s, "property.templates", Value::Null).unwrap();
        run(&mut s, "property_template.new", json!({ "shared": true })).unwrap();
        typed(&mut s, "Machined");
        key(&mut s, "enter");
        run(&mut s, "property_template.add_property", Value::Null).unwrap();
        typed(&mut s, "Supplier");
        key(&mut s, "enter");
        run(&mut s, "property_template.save", Value::Null).unwrap();
        wait(&mut s, "revision 1", |s: &AppState| {
            s.pdm.property_templates.len() == 1 && s.pdm.property_templates[0].revision == 1
        });
        let id = s.pdm.property_templates[0].id.0.to_string();
        run(&mut s, "property.use_template", json!({ "shared": id })).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.property_template().unwrap().label(), "Machined · Rev 1");
        assert!(s.template_update().is_none(), "the latest");
        run(
            &mut s,
            "property.set",
            json!({ "key": "supplier", "value": "Acme" }),
        )
        .unwrap();
        // the next revision: Finish added
        run(&mut s, "property.templates", Value::Null).unwrap();
        assert_eq!(
            s.property_templates
                .as_ref()
                .unwrap()
                .template()
                .unwrap()
                .name,
            "Machined",
            "opened at the template the model uses"
        );
        run(&mut s, "property_template.add_property", Value::Null).unwrap();
        typed(&mut s, "Finish");
        key(&mut s, "enter");
        run(&mut s, "property_template.save", Value::Null).unwrap();
        wait(&mut s, "revision 2", |s: &AppState| {
            s.pdm
                .property_templates
                .first()
                .is_some_and(|t| t.revision == 2)
        });
        // the model keeps Rev 1 until it updates
        assert_eq!(
            s.active().unwrap().property_template().unwrap().label(),
            "Machined · Rev 1"
        );
        assert!(s.template_update().is_some());
        run(&mut s, "property.update_template", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.property_template().unwrap().label(), "Machined · Rev 2");
        let keys: Vec<(String, Group)> = groups(&s);
        assert!(
            keys.contains(&("finish".into(), Group::Template)),
            "{keys:?}"
        );
        let d = s.active().unwrap();
        let supplier = d
            .properties()
            .iter()
            .find(|p| p.property.key == "supplier")
            .unwrap();
        assert_eq!(supplier.property.value, "Acme", "kept");
    }
}
