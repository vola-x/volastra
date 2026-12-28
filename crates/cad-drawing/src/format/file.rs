//! Sheet template files: JSON a person can read and a
//! text editor can change, one object naming what it is and the version of
//! its layout, then its content:
//!
//! ```json
//! { "kind": "sheet_template", "version": 1, "template": { "title": "...", ... } }
//! ```
//!
//! A file of a newer version is refused by name rather than half read, as
//! a drawing of a newer app is. A fingerprint tells a drawing's copy
//! of a template from the file as it is now: the same content always gives
//! the same fingerprint, on every computer.

use cad_words::drawing::format_file as words;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// A sheet template file's extension.
pub const TEMPLATE_EXTENSION: &str = cad_brand::TEMPLATE_EXT;
/// The layout of the files this version writes, and the newest it reads.
pub const FILE_VERSION: u32 = 1;

/// What a template file says it is.
pub const TEMPLATE_KIND: &str = "sheet_template";

/// Why a file could not be read; the message is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    #[error("{}", cad_words::drawing::format_file::line_line_column_column_message(.column, .line, .message))]
    Json {
        line: usize,
        column: usize,
        message: String,
    },
    #[error("{}", cad_words::drawing::format_file::it_is_not_a_wanted_it(.found, .wanted))]
    Kind { wanted: String, found: String },
    #[error("{}", cad_words::drawing::format_file::newer(.0))]
    Newer(u32),
    #[error("{0}")]
    Io(String),
}

impl FileError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Json {
                line,
                column,
                message,
            } => cad_words::drawing::format_file::line_line_column_column_message(
                column, line, message,
            ),
            Self::Kind { wanted, found } => {
                cad_words::drawing::format_file::it_is_not_a_wanted_it(found, wanted)
            }
            Self::Newer(what) => cad_words::drawing::format_file::newer(what),
            // worded otherwise: as it says itself
            Self::Io(..) => cad_words::Text::verbatim(self.to_string()),
        }
    }
}

/// The key naming what a file is: a word that names no product. Files written before say
/// [`cad_brand::older::CAD`], still read.
pub const KIND_KEY: &str = "kind";

#[derive(Deserialize)]
struct Head {
    #[serde(alias = "palladio")]
    kind: String,
    #[serde(default)]
    version: u32,
}

/// What `kind` says in words.
fn noun(kind: &str) -> &str {
    match kind {
        TEMPLATE_KIND => words::SHEET_TEMPLATE.text(),
        k => k,
    }
}

fn json_error(e: serde_json::Error) -> FileError {
    FileError::Json {
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    }
}

/// Reads a file of `kind`, its content under `key`.
pub fn read_doc<T: DeserializeOwned>(text: &str, kind: &str, key: &str) -> Result<T, FileError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(json_error)?;
    let head: Head = serde_json::from_value(value.clone()).map_err(|_| FileError::Kind {
        wanted: noun(kind).into(),
        found: words::NOTHING_VOLASTRA_KNOWS.text().into(),
    })?;
    if head.kind != kind {
        return Err(FileError::Kind {
            wanted: noun(kind).into(),
            found: words::a_kind(noun(&head.kind)).to_string(),
        });
    }
    if head.version > FILE_VERSION {
        return Err(FileError::Newer(head.version));
    }
    let Some(body) = value.get(key) else {
        return Err(FileError::Json {
            line: 1,
            column: 1,
            message: words::it_has_no_key(key).to_string(),
        });
    };
    // read again from the text for an error that says where it is: from
    // the value it would say line 0
    T::deserialize(body).map_err(|_| located::<T>(text, key))
}

/// The error of reading `key` from `text`, with its line and column.
fn located<T: DeserializeOwned>(text: &str, key: &str) -> FileError {
    // a map of the head and the content, read in one pass so serde's
    // position is the text's
    struct Visit<T>(String, std::marker::PhantomData<T>);
    impl<'de, T: DeserializeOwned> serde::de::Visitor<'de> for Visit<T> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str(words::AN_OBJECT.text())
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while let Some(k) = map.next_key::<String>()? {
                if k == self.0 {
                    map.next_value::<T>()?;
                } else {
                    map.next_value::<serde::de::IgnoredAny>()?;
                }
            }
            Ok(())
        }
    }
    let mut de = serde_json::Deserializer::from_str(text);
    match serde::Deserializer::deserialize_map(
        &mut de,
        Visit::<T>(key.to_owned(), std::marker::PhantomData),
    ) {
        Err(e) => json_error(e),
        Ok(()) => FileError::Json {
            line: 1,
            column: 1,
            message: words::IT_COULD_NOT_BE_READ.text().into(),
        },
    }
}

/// A file's object: what it is and its version first, then its content,
/// each field in the order its type declares it (a `Value` would sort
/// them by name).
struct Doc<'a, T> {
    kind: &'a str,
    key: &'a str,
    value: &'a T,
}

impl<T: Serialize> Serialize for Doc<'_, T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(3))?;
        m.serialize_entry(KIND_KEY, self.kind)?;
        m.serialize_entry("version", &FILE_VERSION)?;
        m.serialize_entry(self.key, self.value)?;
        m.end()
    }
}

/// Writes a file of `kind`, its content under `key`, laid out for reading.
pub fn write_doc<T: Serialize>(value: &T, kind: &str, key: &str) -> String {
    // a template is plain data: nothing in them fails to
    // serialise (no maps keyed by anything but strings)
    let mut out = serde_json::to_string_pretty(&Doc { kind, key, value }).unwrap_or_default();
    out.push('\n');
    out
}

/// 64-bit FNV-1a, as hex: small, fast and the same on every computer and
/// every version of Rust (the standard hasher is neither promised).
pub fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::read_template;

    #[test]
    fn what_cannot_be_read_says_why_and_where() {
        let e = read_template(
            "{ \"kind\": \"sheet_template\", \"version\": 1, \"template\": { \"title\": 3 } }",
        )
        .unwrap_err();
        match e {
            FileError::Json { line, column, .. } => assert!(line == 1 && column > 50, "{column}"),
            other => panic!("{other:?}"),
        }
        let e = read_template("{\n\"kind\": \"sheet_template\",\n\"version\": 1,\n\"template\": {\n\"title\": \"A\",\n\"drawing\": 4\n}\n}")
            .unwrap_err();
        assert!(matches!(e, FileError::Json { line: 6, .. }), "{e:?}");
        assert_eq!(
            read_template("{ \"kind\": \"sheet_format\", \"version\": 1 }").unwrap_err(),
            FileError::Kind {
                wanted: "sheet template".into(),
                found: "a sheet_format".into()
            }
        );
        assert_eq!(
            read_template("{ \"kind\": \"sheet_template\", \"version\": 9, \"template\": {} }")
                .unwrap_err(),
            FileError::Newer(9)
        );
        assert!(matches!(
            read_template("[1, 2]"),
            Err(FileError::Kind { .. })
        ));
        assert!(matches!(
            read_template("{ nope"),
            Err(FileError::Json { .. })
        ));
        assert!(FileError::Newer(9).to_string().starts_with(concat!(
            "The file is from a newer version of ",
            cad_brand::app!()
        )));
        assert_eq!(fnv(b""), "cbf29ce484222325");
    }
}
