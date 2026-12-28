//! The organisation's property templates: named lists of
//! property definitions a model takes as its Template properties, kept once
//! for all the organisation's projects, as its bend tables are.
//!
//! Each save is a revision, kept for good. A model takes a copy and says
//! which revision it took, so a template changing here changes no model: its
//! copy changes when someone asks (its panel's Update), and the app says
//! when there is a newer one.

use crate::*;

id!(
    /// A property template of the organisation's.
    PropertyTemplateId
);

/// How many properties a template may list.
pub const PROPERTY_TEMPLATE_PROPERTIES_MAX: usize = 500;
/// A template's name's length at most, in bytes; a property's the same.
pub const PROPERTY_TEMPLATE_NAME_MAX: usize = 200;

/// One property a template lists, as the app's model defines one
/// (`cad_core::properties::TemplateProperty`): its name, its kind as
/// the app writes it (`{"type": "choice", "choices": [...]}`), whether it
/// is required and what its value starts as.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplatePropertyDef {
    pub name: String,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub kind: serde_json::Value,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub starts: String,
}

/// What a template says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PropertyTemplateBody {
    pub name: String,
    #[serde(default)]
    pub properties: Vec<TemplatePropertyDef>,
}

impl PropertyTemplateBody {
    /// Whether a template can be kept: a name, each property named, not too
    /// many. What a model makes of it the app checks (the app's own rules).
    pub fn check(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Type a name for the template".to_owned());
        }
        if name.len() > PROPERTY_TEMPLATE_NAME_MAX {
            return Err("That name is too long".to_owned());
        }
        if self.properties.len() > PROPERTY_TEMPLATE_PROPERTIES_MAX {
            return Err(format!(
                "A template can have at most {PROPERTY_TEMPLATE_PROPERTIES_MAX} properties"
            ));
        }
        for p in &self.properties {
            let n = p.name.trim();
            if n.is_empty() {
                return Err("Type a name for every property in the template".to_owned());
            }
            if n.len() > PROPERTY_TEMPLATE_NAME_MAX {
                return Err(format!("The name {n} is too long"));
            }
        }
        Ok(())
    }
}

/// A template as the organisation has it now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedPropertyTemplate {
    pub id: PropertyTemplateId,
    /// 1 for the first; rises with each save.
    pub revision: u32,
    #[serde(flatten)]
    pub body: PropertyTemplateBody,
    /// Who saved this revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
}

/// A new template, or the next revision of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavePropertyTemplate {
    /// Whoever makes it names it (the crate's rule for ids).
    pub id: PropertyTemplateId,
    /// The revision this was changed from; none for a new template. Someone
    /// having saved since is a conflict, so nobody's change is lost without
    /// their knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<u32>,
    #[serde(flatten)]
    pub body: PropertyTemplateBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnPropertyTemplate {
    pub template: PropertyTemplateId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_needs_a_name_and_named_properties() {
        let mut b = PropertyTemplateBody {
            name: "Machined".into(),
            properties: vec![TemplatePropertyDef {
                name: "Finish".into(),
                kind: serde_json::json!({"type": "choice", "choices": ["Plain"]}),
                required: true,
                starts: "Plain".into(),
            }],
        };
        assert!(b.check().is_ok());
        b.properties[0].name = " ".into();
        assert!(b.check().is_err());
        b.name = String::new();
        assert!(b.check().is_err());
        // it reads back as written, the kind as the app wrote it
        let t = SharedPropertyTemplate {
            id: PropertyTemplateId::new(),
            revision: 3,
            body: PropertyTemplateBody {
                name: "Machined".into(),
                properties: vec![],
            },
            by: None,
            at: 0,
        };
        let back: SharedPropertyTemplate =
            serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }
}
