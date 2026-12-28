//! The organisation's sketch entity templates: curves
//! drawn once, a mounting slot or a vent, put down in any part's sketch with
//! Insert Sketch Entity. Anyone in the organisation reads them; its admins
//! change them, as they do its sheet templates.
//!
//! Each save is a version, kept for good: a sketch keeps its own copy of the
//! version it put down and says which, so a template changing here moves no
//! part; the copy changes only when the user picks another version. A
//! template is not an item with branches and locks.
//!
//! The server keeps the template's file as the app wrote it (a `.volaset`,
//! one of the engine's files), in a JSON envelope naming its kind, and
//! checks only that envelope and its size: the app reads the file, with the
//! engine, and refuses to share one the engine could not read.

use crate::*;
use cad_brand::APP;

id!(
    /// A sketch entity template of the organisation's.
    EntityTemplateId
);

/// A template's file may be this many bytes at most, in its envelope: a
/// template is a few kilobytes of curves.
pub const ENTITY_TEMPLATE_BYTES_MAX: usize = 4 * 1024 * 1024;
/// A name's length at most, in bytes.
pub const ENTITY_TEMPLATE_NAME_MAX: usize = 200;
/// A description's length at most, in bytes.
pub const ENTITY_TEMPLATE_DESCRIPTION_MAX: usize = 2000;
/// What the envelope says it holds.
pub const ENTITY_TEMPLATE_KIND: &str = "sketch_entity_template";

/// What a template says, whatever its version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityTemplateBody {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `{"kind": "sketch_entity_template", "file": "<the file, base64>"}`.
    pub content: String,
    /// What this version changed, as whoever saved it says.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub changed: String,
    /// The part it was saved from: said to the reader, never followed. A
    /// template's versions are its own, not the part's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_in: Option<EntityTemplateMadeIn>,
}

/// The part a version of a template was saved from, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityTemplateMadeIn {
    pub title: String,
    /// Its version then, where it was the organisation's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
}

impl EntityTemplateBody {
    /// A template's file put in its envelope.
    pub fn of_file(name: &str, file: &[u8]) -> Self {
        EntityTemplateBody {
            name: name.trim().to_owned(),
            description: String::new(),
            content: serde_json::json!({
                "kind": ENTITY_TEMPLATE_KIND,
                "file": base64::encode(file),
            })
            .to_string(),
            changed: String::new(),
            made_in: None,
        }
    }

    /// Whether it is the template `other` is, whatever each says changed.
    pub fn same_as(&self, other: &Self) -> bool {
        self.name == other.name
            && self.description == other.description
            && self.content == other.content
    }

    /// The template's file out of its envelope.
    pub fn file(&self) -> Result<Vec<u8>, String> {
        let bad = || format!("That is not a sketch entity template from {APP}");
        let head: serde_json::Value = serde_json::from_str(&self.content).map_err(|_| bad())?;
        if head.get("kind").and_then(|v| v.as_str()) != Some(ENTITY_TEMPLATE_KIND) {
            return Err(bad());
        }
        let file = head.get("file").and_then(|v| v.as_str()).ok_or_else(bad)?;
        base64::decode(file).ok_or_else(bad)
    }

    /// Whether it can be kept: the server refuses one that is not a template
    /// in its envelope, as every part of the organisation could put it down.
    pub fn check(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("A sketch entity template needs a name".to_owned());
        }
        if name.len() > ENTITY_TEMPLATE_NAME_MAX {
            return Err("That name is too long".to_owned());
        }
        if self.description.len() > ENTITY_TEMPLATE_DESCRIPTION_MAX {
            return Err("That description is too long".to_owned());
        }
        if self.changed.len() > ENTITY_TEMPLATE_DESCRIPTION_MAX {
            return Err("The description of the change is too long".to_owned());
        }
        if self.content.len() > ENTITY_TEMPLATE_BYTES_MAX {
            return Err("A sketch entity template can be at most 4 MB".to_owned());
        }
        self.file().map(|_| ())
    }
}

/// A template as the organisation has it now, at its latest version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedEntityTemplate {
    pub id: EntityTemplateId,
    /// 1 for the first; rises with each save.
    pub revision: u32,
    #[serde(flatten)]
    pub body: EntityTemplateBody,
    /// Who saved this version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
}

/// A new template, or the next version of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveEntityTemplate {
    /// Whoever makes it names it (the crate's rule for ids).
    pub id: EntityTemplateId,
    /// The version this was changed from; none for a new template. Someone
    /// having saved since is a conflict, so nobody's change is lost without
    /// their knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<u32>,
    #[serde(flatten)]
    pub body: EntityTemplateBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnEntityTemplate {
    pub entry: EntityTemplateId,
}

/// One version of a template, as its list of versions says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityTemplateVersion {
    pub revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
    /// What it changed, and the part it was saved from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub changed: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_in: Option<EntityTemplateMadeIn>,
}

/// One version of a template asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnEntityTemplateVersion {
    pub entry: EntityTemplateId,
    pub revision: u32,
}

/// A template a version's sketches keep copies of: which,
/// at which of its versions, and how many copies. A commit's manifest lists
/// them (`Manifest::entity_templates`), so the server can say where each is
/// used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityTemplateUse {
    pub entry: EntityTemplateId,
    pub revision: u32,
    #[serde(default)]
    pub count: u32,
}

/// A branch whose newest version keeps copies of a template, as
/// `entity_templates.used_in` says it: the item, the template's version its
/// sketches keep and how many copies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityTemplateUser {
    pub item: ItemId,
    pub kind: ItemKind,
    pub title: String,
    pub branch: BranchId,
    pub version: VersionId,
    pub revision: u32,
    pub count: u32,
}

/// Base64 (RFC 4648, with padding) for a template's file in its envelope:
/// a few lines here rather than a crate for it.
pub mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// None where the text is not base64.
    pub fn decode(text: &str) -> Option<Vec<u8>> {
        let text = text.trim_end_matches('=').as_bytes();
        let value = |c: u8| ALPHABET.iter().position(|a| *a == c).map(|v| v as u32);
        let mut out = Vec::with_capacity(text.len() * 3 / 4);
        for chunk in text.chunks(4) {
            if chunk.len() == 1 {
                return None;
            }
            let mut n = 0u32;
            for (i, c) in chunk.iter().enumerate() {
                n |= value(*c)? << (18 - 6 * i);
            }
            out.push((n >> 16) as u8);
            if chunk.len() > 2 {
                out.push((n >> 8) as u8);
            }
            if chunk.len() > 3 {
                out.push(n as u8);
            }
        }
        Some(out)
    }
}
