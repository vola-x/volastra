//! The organisation's sheet templates: one title block, one border and
//! one set of drawing settings for all its projects, kept once.
//!
//! Each save is a revision, kept for good, as a bend table's is: a drawing
//! takes a copy of a template's sheets and says which revision it took, so a template
//! changing here moves no drawing, released or not: the drawing's copy changes only on
//! Reload, and the app says when there is a newer revision. A template is not an item
//! with branches and locks: what pins one for a released drawing is the copy inside the
//! drawing's own file.
//!
//! The server keeps the file's text as the app wrote it (`cad_drawing::format::file`)
//! and checks only that it is a file of its kind and not too large: the app reads it, and
//! refuses to save one it could not read back.

use crate::*;
use cad_brand::APP;

id!(
    /// A sheet template of the organisation's.
    SheetLibraryId
);

/// An entry's text may be this many bytes at most: a template with logos is tens of
/// kilobytes.
pub const SHEET_LIBRARY_BYTES_MAX: usize = 8 * 1024 * 1024;
/// A name's length at most, in bytes.
pub const SHEET_LIBRARY_NAME_MAX: usize = 200;
/// A description's length at most, in bytes.
pub const SHEET_LIBRARY_DESCRIPTION_MAX: usize = 2000;

/// What an entry is: a sheet template, the one kind for now (a library of styles may
/// join it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetLibraryKind {
    /// A sheet template: settings, styles, and a sheet per paper with its border, zones,
    /// title block and logo.
    Template,
}

impl SheetLibraryKind {
    /// What the file says it is (`"kind"` in its first line; the app's
    /// older name in one written before).
    pub fn file_kind(self) -> &'static str {
        match self {
            SheetLibraryKind::Template => "sheet_template",
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            SheetLibraryKind::Template => "sheet template",
        }
    }
}

/// What an entry says, whatever its revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetLibraryBody {
    pub kind: SheetLibraryKind,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The file's text, as the app writes a `.vola-template`.
    pub content: String,
}

impl SheetLibraryBody {
    /// Whether it can be kept: the server refuses one that is not a file of its kind, as
    /// every drawing of the organisation would take it.
    pub fn check(&self) -> Result<(), String> {
        let noun = self.kind.noun();
        let name = self.name.trim();
        if name.is_empty() {
            return Err(format!("A {noun} needs a name"));
        }
        if name.len() > SHEET_LIBRARY_NAME_MAX {
            return Err("That name is too long".to_owned());
        }
        if self.description.len() > SHEET_LIBRARY_DESCRIPTION_MAX {
            return Err("That description is too long".to_owned());
        }
        if self.content.len() > SHEET_LIBRARY_BYTES_MAX {
            return Err(format!("A {noun} can be at most 8 MB"));
        }
        let head: serde_json::Value = serde_json::from_str(&self.content)
            .map_err(|_| format!("That is not a {noun} from {APP}"))?;
        let kind = head.get("kind").or_else(|| head.get(cad_brand::older::CAD));
        if kind.and_then(|v| v.as_str()) != Some(self.kind.file_kind()) {
            return Err(format!("That is not a {noun} from {APP}"));
        }
        Ok(())
    }
}

/// An entry as the organisation has it now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedSheetLibraryEntry {
    pub id: SheetLibraryId,
    /// 1 for the first; rises with each save.
    pub revision: u32,
    #[serde(flatten)]
    pub body: SheetLibraryBody,
    /// Who saved this revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    pub at: i64,
}

/// A new entry, or the next revision of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveSheetLibraryEntry {
    /// Whoever makes it names it (the crate's rule for ids).
    pub id: SheetLibraryId,
    /// The revision this was changed from; none for a new entry. Someone having saved
    /// since is a conflict, so nobody's title block is lost without their knowing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<u32>,
    #[serde(flatten)]
    pub body: SheetLibraryBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnSheetLibraryEntry {
    pub entry: SheetLibraryId,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(kind: SheetLibraryKind, content: &str) -> SheetLibraryBody {
        SheetLibraryBody {
            kind,
            name: "Acme A-size".into(),
            description: String::new(),
            content: content.into(),
        }
    }

    #[test]
    fn only_a_file_of_its_kind_is_kept() {
        let t = r#"{ "kind": "sheet_template", "version": 1, "template": {} }"#;
        assert!(body(SheetLibraryKind::Template, t).check().is_ok());
        let other = r#"{ "kind": "sheet_format", "version": 1, "format": {} }"#;
        assert!(body(SheetLibraryKind::Template, other).check().is_err());
        assert!(body(SheetLibraryKind::Template, "{ nope").check().is_err());
        assert!(body(SheetLibraryKind::Template, "[]").check().is_err());
        let mut unnamed = body(SheetLibraryKind::Template, t);
        unnamed.name = "  ".into();
        assert_eq!(
            unnamed.check().unwrap_err(),
            "A sheet template needs a name"
        );
        let big = format!(
            r#"{{ "kind": "sheet_template", "pad": "{}" }}"#,
            "x".repeat(SHEET_LIBRARY_BYTES_MAX)
        );
        assert!(body(SheetLibraryKind::Template, &big).check().is_err());
    }

    #[test]
    fn an_entry_reads_back_flat_on_the_wire() {
        let e = SharedSheetLibraryEntry {
            id: SheetLibraryId::new(),
            revision: 2,
            body: body(
                SheetLibraryKind::Template,
                r#"{ "kind": "sheet_template" }"#,
            ),
            by: None,
            at: 7,
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "template");
        assert_eq!(v["name"], "Acme A-size");
        assert_eq!(
            serde_json::from_value::<SharedSheetLibraryEntry>(v).unwrap(),
            e
        );
    }
}
