//! `property.*`: a model's properties, each change one
//! undo step answering its new state (or joining the app's open
//! transaction). The list and what each comes to are the model's
//! (`cad_model`'s, kept with the variables); nothing here builds:
//! a property drives nothing in the model and puts no configuration out
//! of date (`Document::fingerprint` does not read it).

use crate::variables::in_step;
use crate::{Answer, Engine, refuse};
use cad_model::ConfigurationError;
use cad_protocol::RpcError;
use cad_protocol::methods::property as pp;

fn no(e: ConfigurationError) -> RpcError {
    refuse(e.0)
}

pub fn add(e: &mut Engine, p: pp::AddParams) -> Answer {
    in_step(e, p.doc, "Add Property", |d, _| {
        d.model
            .add_property(&p.name, &p.kind, p.required, &p.starts)
            .map(|_| ())
            .map_err(no)
    })
}

pub fn rename(e: &mut Engine, p: pp::RenameParams) -> Answer {
    in_step(e, p.doc, "Rename Property", |d, _| {
        d.model
            .rename_property(p.key.trim(), &p.name)
            .map(|_| ())
            .map_err(no)
    })
}

pub fn delete(e: &mut Engine, p: pp::KeyParams) -> Answer {
    in_step(e, p.doc, "Delete Property", |d, _| {
        d.model.remove_property(p.key.trim()).map_err(no)
    })
}

pub fn move_to(e: &mut Engine, p: pp::MoveParams) -> Answer {
    in_step(e, p.doc, "Move Property", |d, _| {
        d.model.move_property(p.key.trim(), p.to).map_err(no)
    })
}

pub fn set(e: &mut Engine, p: pp::SetParams) -> Answer {
    in_step(e, p.doc, "Edit Property", |d, _| {
        d.model.set_property(p.key.trim(), &p.value).map_err(no)
    })
}

pub fn set_required(e: &mut Engine, p: pp::SetRequiredParams) -> Answer {
    let step = if p.required {
        "Make Property Required"
    } else {
        "Make Property Optional"
    };
    in_step(e, p.doc, step, |d, _| {
        d.model
            .set_property_required(p.key.trim(), p.required)
            .map_err(no)
    })
}

pub fn use_template(e: &mut Engine, p: pp::UseTemplateParams) -> Answer {
    in_step(e, p.doc, "Use Template", |d, _| {
        d.model.use_template(&p.template).map_err(no)
    })
}

pub fn remove_template(e: &mut Engine, p: pp::DocParams) -> Answer {
    in_step(e, p.doc, "Remove Template", |d, _| {
        d.model.remove_template().map_err(no)
    })
}

pub fn set_kind(e: &mut Engine, p: pp::SetKindParams) -> Answer {
    in_step(e, p.doc, "Change Property Kind", |d, _| {
        d.model.set_property_kind(p.key.trim(), &p.kind).map_err(no)
    })
}

/// The part number and description a file from before this kept only in
/// the app's `pdm` section (`{part_number, description}`, written
/// for the PDM's items) are the model's as it opens, where the model
/// says none: the file is read as what it says, outside the undo history.
pub(crate) fn adopt_from_sections(
    m: &mut cad_model::Model<cad_features::Feature>,
    data: &std::collections::BTreeMap<String, serde_json::Value>,
) {
    let Some(section) = data.get("pdm") else {
        return;
    };
    let read = |k: &str| {
        section
            .get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (number, description) = (read("part_number"), read("description"));
    m.adopt_properties(&[
        ("part_number", number.as_str()),
        ("description", description.as_str()),
    ]);
}
