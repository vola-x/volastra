use cad_protocol::envelope::RpcError;
use cad_protocol::framing::FrameError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum KernelError {
    /// The kernel answered with an error envelope.
    #[error("{}", cad_words::kernel::error::kernel_value(.0.to_string()))]
    Rpc(#[from] RpcError),
    #[error("{}", cad_words::kernel::error::kernel_process_is_gone_value(.0))]
    Disconnected(String),
    #[error("{}", cad_words::kernel::error::transport_value(.0))]
    Transport(#[from] FrameError),
    #[error("{}", cad_words::kernel::error::serialisation_value(.0))]
    Serde(#[from] serde_json::Error),
    #[error("{}", cad_words::kernel::error::attachments_value(.0))]
    Attachments(#[from] cad_protocol::attachments::AttachmentError),
    /// A shape sent as pieces that does not fit together.
    #[error("{}", cad_words::kernel::error::mesh_pieces_value(.0))]
    Pieces(String),
    /// The engine could not start: which step, and its
    /// last words.
    #[error("{}", cad_words::kernel::error::could_not_start_the_engine_value(.0))]
    Start(#[from] crate::launcher::StartFailure),
}

impl KernelError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Rpc(what) => cad_words::kernel::error::kernel_value(what.shown()),
            Self::Disconnected(what) => {
                cad_words::kernel::error::kernel_process_is_gone_value(what)
            }
            Self::Transport(what) => cad_words::kernel::error::transport_value(what),
            Self::Serde(what) => cad_words::kernel::error::serialisation_value(what),
            Self::Attachments(what) => cad_words::kernel::error::attachments_value(what),
            Self::Pieces(what) => cad_words::kernel::error::mesh_pieces_value(what),
            Self::Start(what) => cad_words::kernel::error::could_not_start_the_engine_value(what),
        }
    }
}

impl KernelError {
    pub fn rpc(&self) -> Option<&RpcError> {
        match self {
            KernelError::Rpc(e) => Some(e),
            _ => None,
        }
    }

    /// What the engine itself said (`data.raw`), for the Details a user
    /// opens on request; the message is in the app's words. For a failure of the connection, the parser
    /// or the start, its own words, which the message never shows: `cad-ui`'s `engine::say` says
    /// it in a sentence.
    pub fn detail(&self) -> Option<String> {
        match self {
            KernelError::Rpc(rpc) => rpc
                .data
                .as_ref()?
                .get("raw")?
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            other => Some(other.to_string()),
        }
    }

    /// The request never reached the engine: it had stopped before it was
    /// asked, as against one it stopped while working on.
    pub fn never_reached(&self) -> bool {
        matches!(self, KernelError::Disconnected(why) if why == crate::client::CLOSED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::envelope::ErrorCode;

    #[test]
    fn the_engines_words_are_the_detail() {
        let e = KernelError::Rpc(RpcError {
            code: ErrorCode::InvalidParams,
            message: "The profile could not be revolved about that axis".into(),
            data: Some(serde_json::json!({ "raw": "BRep_API: command not done" })),
            text: None,
        });
        assert_eq!(e.detail().as_deref(), Some("BRep_API: command not done"));
        let plain = KernelError::Rpc(RpcError {
            code: ErrorCode::InvalidParams,
            message: "Type a distance".into(),
            data: None,
            text: None,
        });
        assert_eq!(plain.detail(), None);
    }

    /// The pipe's, the parser's and the start's own text
    /// are the Details, every one of them (`engine::say` is the sentence).
    #[test]
    fn the_transport_and_the_parser_are_the_detail() {
        let parse = serde_json::from_str::<serde_json::Value>("{\"tree\": ").unwrap_err();
        let unread = KernelError::Serde(parse);
        let pipe = KernelError::Transport(FrameError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "failed to fill whole buffer",
        )));
        let start = KernelError::Start(crate::launcher::StartFailure::Protocol {
            expected: 3,
            actual: 2,
        });
        for e in [&unread, &pipe, &start] {
            assert!(e.detail().is_some_and(|d| !d.is_empty()), "{e}: no Details");
        }
        assert!(pipe.detail().unwrap().contains("fill whole buffer"));
        assert!(unread.detail().unwrap().contains("line 1"));
    }

    #[test]
    fn a_broken_connection_keeps_its_words_for_the_details() {
        // The message is a sentence; these are its Details
        let e = KernelError::Disconnected("failed to fill whole buffer".into());
        assert_eq!(
            e.detail().as_deref(),
            Some("the engine is no longer running: failed to fill whole buffer")
        );
        assert!(!e.never_reached(), "it stopped while working on it");
        let closed = KernelError::Disconnected(crate::client::CLOSED.into());
        assert!(closed.never_reached(), "it had stopped before");
    }
}
