//! The organisation's materials and finishes: kept once so all its
//! projects weigh and show the same, as its bend tables are.
//!
//! Each save is a revision, kept for good. A part keeps a copy of the ones its bodies
//! use and says which revision each is, so one changing here changes no part, released
//! or not: the part's copy changes only when someone asks, and the app says when there
//! is a newer one.

use crate::*;

id!(
    /// A material or finish of the organisation's: the id it has in every part and
    /// library, so one moved here from a part is still the one its bodies use.
    MaterialId
);

/// A name's length at most, in bytes.
pub const MATERIAL_NAME_MAX: usize = 200;
/// What an entry says at most, in bytes of JSON: a bend table is in it.
pub const MATERIAL_BODY_MAX: usize = 512 * 1024;

/// Which section it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Material,
    Finish,
}

impl MaterialKind {
    pub fn word(self) -> &'static str {
        match self {
            MaterialKind::Material => "material",
            MaterialKind::Finish => "finish",
        }
    }
}

/// What an entry says, whatever its revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialBody {
    pub kind: MaterialKind,
    pub name: String,
    /// The rest as the app writes it (`cad_core::materials`): its look, and a
    /// material's density, what it is a version of and is filled with, and bend table.
    pub entry: serde_json::Value,
}

impl MaterialBody {
    /// Whether it can be kept: a name, and an entry a part could weigh with. The rest
    /// is the app's to read.
    pub fn check(&self) -> Result<(), String> {
        let kind = self.kind.word();
        let name = self.name.trim();
        if name.is_empty() {
            return Err(format!("A {kind} needs a name"));
        }
        if name.len() > MATERIAL_NAME_MAX {
            return Err("That name is too long".to_owned());
        }
        let Some(entry) = self.entry.as_object() else {
            return Err(format!("That is not a {kind}"));
        };
        if self.kind == MaterialKind::Material
            && !entry
                .get("density")
                .and_then(serde_json::Value::as_f64)
                .is_some_and(|d| d.is_finite() && d > 0.0)
        {
            return Err("The density must be more than 0".to_owned());
        }
        if self.entry.to_string().len() > MATERIAL_BODY_MAX {
            return Err(format!("That {kind} is too large to save"));
        }
        Ok(())
    }
}

/// An entry as the organisation has it now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedMaterial {
    pub id: MaterialId,
    /// 1 for the first; rises with each save.
    pub revision: u32,
    #[serde(flatten)]
    pub body: MaterialBody,
    /// Who saved this revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
}

/// A new entry, or the next revision of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveMaterial {
    pub id: MaterialId,
    /// The revision this was changed from; none for a new entry. Someone having saved
    /// since is a conflict, so nobody's figures are lost without their knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<u32>,
    #[serde(flatten)]
    pub body: MaterialBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnMaterial {
    pub material: MaterialId,
}
