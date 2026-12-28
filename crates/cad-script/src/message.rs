//! A request and its answer: a line of JSON each, the answers in the order
//! of a connection's requests.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A line longer than this is no request.
pub const MOST: u64 = 32 * 1024 * 1024;

/// Which document a request is of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Which {
    /// By its number (`doc.list`).
    Id(u64),
    /// By its name, or its file's path.
    Name(String),
}

impl Which {
    /// As the command line takes it: a number, else a name.
    pub fn read(text: &str) -> Which {
        match text.trim().parse() {
            Ok(n) => Which::Id(n),
            Err(_) => Which::Name(text.trim().to_owned()),
        }
    }
}

/// What a program asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Answered with it.
    #[serde(default)]
    pub id: u64,
    /// The action, by its id ([`crate::actions`]).
    #[serde(rename = "do")]
    pub action: String,
    /// The document it is of: the one the terminal was opened for, or the
    /// one showing, where none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<Which>,
    /// The terminal it was asked in ([`crate::TERMINAL_VAR`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<u64>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub args: Value,
}

/// What the app answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub id: u64,
    pub ok: bool,
    /// What came of it.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub result: Value,
    /// Why it was not done: a sentence, as the app says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What the engine itself said, where it said more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What the app says besides, where it was done: what it broke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

impl Answer {
    pub fn done(id: u64, result: Value) -> Answer {
        Answer {
            id,
            ok: true,
            result,
            error: None,
            detail: None,
            said: None,
        }
    }

    pub fn refused(id: u64, error: impl Into<String>) -> Answer {
        Answer {
            id,
            ok: false,
            result: Value::Null,
            error: Some(error.into()),
            detail: None,
            said: None,
        }
    }

    pub fn saying(mut self, said: Option<String>) -> Answer {
        self.said = said;
        self
    }

    pub fn with_detail(mut self, detail: Option<String>) -> Answer {
        self.detail = detail.filter(|d| !d.trim().is_empty());
        self
    }
}
