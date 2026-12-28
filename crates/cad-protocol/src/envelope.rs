//! JSON header of every frame.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use thiserror::Error;

/// Element type of a binary attachment. Little-endian, tightly packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DType {
    F32,
    F64,
    U8,
    U16,
    U32,
    I32,
}

impl DType {
    pub fn size(self) -> usize {
        match self {
            DType::U8 => 1,
            DType::U16 => 2,
            DType::F32 | DType::U32 | DType::I32 => 4,
            DType::F64 => 8,
        }
    }
}

/// Describes one binary attachment that follows the header in the frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentMeta {
    /// Name the method documents, e.g. `positions`, `indices`.
    pub name: String,
    pub dtype: DType,
    /// Logical shape, e.g. `[n, 3]` for xyz triples. Product times dtype size
    /// must equal `len`.
    pub shape: Vec<u64>,
    /// Byte length.
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Envelope {
    Request {
        id: u64,
        method: String,
        #[serde(default)]
        params: Value,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentMeta>,
    },
    Response {
        id: u64,
        #[serde(default)]
        result: Value,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentMeta>,
    },
    Error {
        id: u64,
        error: RpcError,
    },
    /// Unsolicited message from the kernel (log lines, progress, document
    /// changed by a recompute).
    Event {
        event: String,
        #[serde(default)]
        params: Value,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentMeta>,
    },
}

impl Envelope {
    pub fn attachments(&self) -> &[AttachmentMeta] {
        match self {
            Envelope::Request { attachments, .. }
            | Envelope::Response { attachments, .. }
            | Envelope::Event { attachments, .. } => attachments,
            Envelope::Error { .. } => &[],
        }
    }

    pub fn id(&self) -> Option<u64> {
        match self {
            Envelope::Request { id, .. }
            | Envelope::Response { id, .. }
            | Envelope::Error { id, .. } => Some(*id),
            Envelope::Event { .. } => None,
        }
    }
}

/// Error codes. Negative codes follow JSON-RPC; positive ones are ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "i32", from = "i32")]
pub enum ErrorCode {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Internal,
    /// FreeCAD or OCCT raised. `data.traceback` carries the Python traceback.
    KernelError,
    DocumentNotFound,
    ObjectNotFound,
    /// A recompute ran and at least one object failed. `data.failures` lists them.
    RecomputeFailed,
    /// The sketch solver reported conflicts / redundancies / failure.
    SolverFailed,
    /// The app stopped the request while it ran (`kernel.stop`): an
    /// Import reading its file or making its bodies.
    Stopped,
    NotImplemented,
    /// Not a known code; carries the raw number.
    Unknown(i32),
}

impl From<ErrorCode> for i32 {
    fn from(code: ErrorCode) -> i32 {
        match code {
            ErrorCode::ParseError => -32700,
            ErrorCode::InvalidRequest => -32600,
            ErrorCode::MethodNotFound => -32601,
            ErrorCode::InvalidParams => -32602,
            ErrorCode::Internal => -32603,
            ErrorCode::KernelError => 1000,
            ErrorCode::DocumentNotFound => 1001,
            ErrorCode::ObjectNotFound => 1002,
            ErrorCode::RecomputeFailed => 1010,
            ErrorCode::SolverFailed => 1020,
            ErrorCode::Stopped => 1030,
            ErrorCode::NotImplemented => 1900,
            ErrorCode::Unknown(n) => n,
        }
    }
}

impl From<i32> for ErrorCode {
    fn from(n: i32) -> Self {
        match n {
            -32700 => ErrorCode::ParseError,
            -32600 => ErrorCode::InvalidRequest,
            -32601 => ErrorCode::MethodNotFound,
            -32602 => ErrorCode::InvalidParams,
            -32603 => ErrorCode::Internal,
            1000 => ErrorCode::KernelError,
            1001 => ErrorCode::DocumentNotFound,
            1002 => ErrorCode::ObjectNotFound,
            1010 => ErrorCode::RecomputeFailed,
            1020 => ErrorCode::SolverFailed,
            1030 => ErrorCode::Stopped,
            1900 => ErrorCode::NotImplemented,
            other => ErrorCode::Unknown(other),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Error)]
#[error("{code:?}: {message}")]
pub struct RpcError {
    pub code: ErrorCode,
    /// The sentence in English: for a log line, the Terminal, an extension
    /// and a reader older than `text`.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// The sentence by its id in the catalogue and its arguments, where the
    /// sender made it from one: what the app shows, in its
    /// language. None for a sentence not in the catalogue.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "cad_words::wire::option"
    )]
    pub text: Option<cad_words::Text>,
}

impl RpcError {
    /// An error saying `text`: its English as `message`, and the text itself
    /// where it is the catalogue's.
    pub fn new(code: ErrorCode, text: impl Into<cad_words::Text>) -> RpcError {
        let text = text.into();
        if text.id().is_none() {
            cad_words::audit("error", &text.english());
        }
        RpcError {
            code,
            message: text.english(),
            data: None,
            text: text.id().is_some().then_some(text),
        }
    }

    /// What the app shows of it: the catalogue's text, else the English as it
    /// came.
    pub fn shown(&self) -> cad_words::Text {
        self.text
            .clone()
            .unwrap_or_else(|| cad_words::Text::verbatim(self.message.clone()))
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_json_shape() {
        let req = Envelope::Request {
            id: 7,
            method: "doc.open".into(),
            params: json!({"path": "/tmp/a.FCStd"}),
            attachments: vec![],
        };
        let text = serde_json::to_string(&req).unwrap();
        assert_eq!(
            text,
            r#"{"type":"request","id":7,"method":"doc.open","params":{"path":"/tmp/a.FCStd"}}"#
        );
    }

    #[test]
    fn error_code_round_trip() {
        let err = RpcError {
            code: ErrorCode::RecomputeFailed,
            message: "Pad failed".into(),
            data: None,
            text: None,
        };
        let text = serde_json::to_string(&err).unwrap();
        assert_eq!(text, r#"{"code":1010,"message":"Pad failed"}"#);
        let back: RpcError = serde_json::from_str(&text).unwrap();
        assert_eq!(back.code, ErrorCode::RecomputeFailed);
        let unknown: RpcError = serde_json::from_str(r#"{"code":4242,"message":"?"}"#).unwrap();
        assert_eq!(unknown.code, ErrorCode::Unknown(4242));
        // a request the app stopped, as the kernel says it
        let stopped: RpcError =
            serde_json::from_str(r#"{"code":1030,"message":"stopped"}"#).unwrap();
        assert_eq!(stopped.code, ErrorCode::Stopped);
        assert_eq!(i32::from(ErrorCode::Stopped), 1030);
    }

    #[test]
    fn event_has_no_id() {
        let ev: Envelope =
            serde_json::from_str(r#"{"type":"event","event":"log","params":{"level":"info"}}"#)
                .unwrap();
        assert_eq!(ev.id(), None);
    }
}
