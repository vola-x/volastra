//! A two-way framed connection: either side sends requests,
//! answers and events over one pair of byte streams, framed as the
//! kernel's (`cad_protocol::framing`). One reader thread routes
//! answers to the futures waiting for them and hands everything else
//! (the other side's requests and events, and the end) to a channel.
//!
//! The kernel's client (`cad-kernel::client`) only ever asks; an
//! extension also asks the host (`part.mesh`), so this one also answers.

use cad_protocol::envelope::{AttachmentMeta, DType, Envelope, ErrorCode, RpcError};
use cad_protocol::framing::{FrameError, read_frame, write_frame};
use cad_words::extension::connection as words;
use futures::channel::oneshot;
use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CallError {
    /// The other side answered with an error.
    #[error("{0}")]
    Rpc(RpcError),
    #[error("{}", cad_words::extension::connection::the_extension_stopped_value(.0))]
    Closed(String),
    #[error("{}", cad_words::extension::connection::transport_value(.0))]
    Transport(#[from] FrameError),
    #[error("{}", cad_words::extension::connection::serialisation_value(.0))]
    Serde(#[from] serde_json::Error),
}

impl CallError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            // worded otherwise: as it says itself
            Self::Rpc(..) => cad_words::Text::verbatim(self.to_string()),
            Self::Closed(what) => {
                cad_words::extension::connection::the_extension_stopped_value(what)
            }
            Self::Transport(what) => cad_words::extension::connection::transport_value(what),
            Self::Serde(what) => cad_words::extension::connection::serialisation_value(what),
        }
    }
}

impl CallError {
    /// In plain words for the status bar: the extension's own message,
    /// else what happened without the transport's or the parser's text
    /// (logged instead). An internal error that brings
    /// no Details of its own is a bug's, its text Python's or the like
    /// ("'NoneType' object has no attribute 'get'"): said as a sentence,
    /// its text the [`Self::detail`].
    pub fn human(&self) -> cad_words::Text {
        match self {
            CallError::Rpc(e) if Self::unforeseen(e) => {
                words::THE_EXTENSION_COULD_NOT_DO_THAT.into()
            }
            // the extension's own words, as it sent them
            CallError::Rpc(e) => cad_words::Text::verbatim(e.message.clone()),
            CallError::Closed(_) => words::THE_EXTENSION_STOPPED_BEFORE_IT_ANSWERED.into(),
            CallError::Transport(_) | CallError::Serde(_) => {
                log::warn!("an extension's answer: {self}");
                words::THE_EXTENSIONS_ANSWER_COULD_NOT_BE.into()
            }
        }
    }

    /// What the extension, the pipe or the parser said, for the Details
    /// the status bar opens on request: an answer's `data.raw` (Flow
    /// sends what Python said of a bug there), a bug's
    /// text sent as its message, or the transport's.
    pub fn detail(&self) -> Option<String> {
        match self {
            CallError::Rpc(e) if Self::unforeseen(e) => Some(e.message.clone()),
            CallError::Rpc(e) => e
                .data
                .as_ref()
                .and_then(|d| d.get("raw"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            CallError::Closed(_) => None,
            CallError::Transport(_) | CallError::Serde(_) => Some(self.to_string()),
        }
    }

    /// An internal error without Details: its message is a bug's text,
    /// not words for the user.
    fn unforeseen(e: &RpcError) -> bool {
        e.code == ErrorCode::Internal && e.data.as_ref().and_then(|d| d.get("raw")).is_none()
    }
}

/// An answer: the JSON result and the attachments in header order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub result: Value,
    pub metas: Vec<AttachmentMeta>,
    pub attachments: Vec<Vec<u8>>,
}

impl Reply {
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T, CallError> {
        Ok(serde_json::from_value(self.result.clone())?)
    }
}

/// What the other side sent that is not an answer to us.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Request {
        id: u64,
        method: String,
        params: Value,
    },
    Event {
        event: String,
        params: Value,
        metas: Vec<AttachmentMeta>,
        attachments: Vec<Vec<u8>>,
    },
    /// The stream ended or broke; nothing more comes.
    Closed(String),
}

type Pending = HashMap<u64, oneshot::Sender<Result<Reply, CallError>>>;

/// What the reader thread shares with the senders. The writer is not in
/// here: when the last [`Connection`] goes, the stream closes and the
/// other side sees it, even while this side's reader still waits.
struct Shared {
    pending: Mutex<Pending>,
    next_id: AtomicU64,
    closed: AtomicBool,
    reason: Mutex<Option<String>>,
}

struct Inner {
    writer: Mutex<Box<dyn Write + Send>>,
    shared: Arc<Shared>,
}

/// Cheap to clone; clones share the connection.
#[derive(Clone)]
pub struct Connection {
    inner: Arc<Inner>,
}

/// An attachment to send: its name, element type, shape and bytes.
pub struct Outgoing<'a> {
    pub name: &'a str,
    pub dtype: DType,
    pub shape: Vec<u64>,
    pub bytes: &'a [u8],
}

impl<'a> Outgoing<'a> {
    pub fn f32s(name: &'a str, values: &'a [f32], width: u64) -> Self {
        let n = values.len() as u64 / width.max(1);
        Self {
            name,
            dtype: DType::F32,
            shape: if width > 1 { vec![n, width] } else { vec![n] },
            bytes: bytemuck::cast_slice(values),
        }
    }

    pub fn u32s(name: &'a str, values: &'a [u32], width: u64) -> Self {
        let n = values.len() as u64 / width.max(1);
        Self {
            name,
            dtype: DType::U32,
            shape: if width > 1 { vec![n, width] } else { vec![n] },
            bytes: bytemuck::cast_slice(values),
        }
    }

    fn meta(&self) -> AttachmentMeta {
        AttachmentMeta {
            name: self.name.to_owned(),
            dtype: self.dtype,
            shape: self.shape.clone(),
            len: self.bytes.len() as u64,
        }
    }
}

impl Connection {
    /// Starts the reader thread over `reader`; returns the connection, the
    /// channel of incoming requests and events, and the thread.
    pub fn new(
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
    ) -> (Self, crossbeam_channel::Receiver<Incoming>, JoinHandle<()>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let shared = Arc::new(Shared {
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            reason: Mutex::new(None),
        });
        let inner = Arc::new(Inner {
            writer: Mutex::new(writer),
            shared: Arc::clone(&shared),
        });
        let reading = shared;
        let handle = thread::Builder::new()
            .name("cad-extension-reader".into())
            .spawn(move || reader_loop(reader, reading, tx))
            .expect("spawn extension reader thread");
        (Self { inner }, rx, handle)
    }

    pub fn is_closed(&self) -> bool {
        self.inner.shared.closed.load(Ordering::SeqCst)
    }

    /// Sends a request; the future resolves with the answer.
    pub fn call(
        &self,
        method: &str,
        params: impl Serialize,
    ) -> impl Future<Output = Result<Reply, CallError>> + Send + 'static {
        let (tx, rx) = oneshot::channel();
        let early = (|| {
            if self.is_closed() {
                return Some(CallError::Closed(self.reason()));
            }
            let params = match serde_json::to_value(params) {
                Ok(v) => v,
                Err(e) => return Some(CallError::Serde(e)),
            };
            let id = self.inner.shared.next_id.fetch_add(1, Ordering::SeqCst);
            self.inner.shared.pending.lock().insert(id, tx);
            let envelope = Envelope::Request {
                id,
                method: method.to_owned(),
                params,
                attachments: vec![],
            };
            if let Err(e) = write_frame(&mut *self.inner.writer.lock(), &envelope, &[]) {
                self.inner.shared.pending.lock().remove(&id);
                return Some(CallError::Transport(e));
            }
            None
        })();
        async move {
            if let Some(e) = early {
                return Err(e);
            }
            rx.await
                .unwrap_or_else(|_| Err(CallError::Closed(words::NO_ANSWER.text().into())))
        }
    }

    /// [`Connection::call`], waiting here (tests and tools only).
    pub fn call_blocking(&self, method: &str, params: impl Serialize) -> Result<Reply, CallError> {
        futures::executor::block_on(self.call(method, params))
    }

    /// Answers the other side's request `id`.
    pub fn respond(
        &self,
        id: u64,
        result: impl Serialize,
        attachments: &[Outgoing<'_>],
    ) -> Result<(), CallError> {
        let envelope = Envelope::Response {
            id,
            result: serde_json::to_value(result)?,
            attachments: attachments.iter().map(Outgoing::meta).collect(),
        };
        let bytes: Vec<&[u8]> = attachments.iter().map(|a| a.bytes).collect();
        write_frame(&mut *self.inner.writer.lock(), &envelope, &bytes)?;
        Ok(())
    }

    /// Refuses the other side's request `id`, in plain words. They go in English and by
    /// their id: an extension tells one refusal from another by the id.
    pub fn respond_error(
        &self,
        id: u64,
        code: ErrorCode,
        text: impl Into<cad_words::Text>,
    ) -> Result<(), CallError> {
        let envelope = Envelope::Error {
            id,
            error: RpcError::new(code, text),
        };
        write_frame(&mut *self.inner.writer.lock(), &envelope, &[])?;
        Ok(())
    }

    /// Sends an event (tests play the extension's side with this).
    pub fn notify(
        &self,
        event: &str,
        params: impl Serialize,
        attachments: &[Outgoing<'_>],
    ) -> Result<(), CallError> {
        let envelope = Envelope::Event {
            event: event.to_owned(),
            params: serde_json::to_value(params)?,
            attachments: attachments.iter().map(Outgoing::meta).collect(),
        };
        let bytes: Vec<&[u8]> = attachments.iter().map(|a| a.bytes).collect();
        write_frame(&mut *self.inner.writer.lock(), &envelope, &bytes)?;
        Ok(())
    }

    /// Requests sent and not answered yet.
    pub fn in_flight(&self) -> usize {
        self.inner.shared.pending.lock().len()
    }

    fn reason(&self) -> String {
        self.inner
            .shared
            .reason
            .lock()
            .clone()
            .unwrap_or_else(|| "closed".into())
    }
}

fn reader_loop(
    mut reader: Box<dyn Read + Send>,
    inner: Arc<Shared>,
    incoming: crossbeam_channel::Sender<Incoming>,
) {
    let reason = loop {
        let frame = match read_frame(&mut reader) {
            Ok(f) => f,
            Err(FrameError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break words::IT_CLOSED_ITS_OUTPUT.text().to_owned();
            }
            Err(e) => break e.to_string(),
        };
        match frame.envelope {
            Envelope::Response {
                id,
                result,
                attachments,
            } => {
                if let Some(tx) = inner.pending.lock().remove(&id) {
                    let _ = tx.send(Ok(Reply {
                        result,
                        metas: attachments,
                        attachments: frame.attachments,
                    }));
                } else {
                    log::warn!("extension answered unknown request #{id}");
                }
            }
            Envelope::Error { id, error } => {
                if let Some(tx) = inner.pending.lock().remove(&id) {
                    let _ = tx.send(Err(CallError::Rpc(error)));
                }
            }
            Envelope::Request {
                id, method, params, ..
            } => {
                let _ = incoming.send(Incoming::Request { id, method, params });
            }
            Envelope::Event {
                event,
                params,
                attachments,
            } => {
                let _ = incoming.send(Incoming::Event {
                    event,
                    params,
                    metas: attachments,
                    attachments: frame.attachments,
                });
            }
        }
    };
    *inner.reason.lock() = Some(reason.clone());
    inner.closed.store(true, Ordering::SeqCst);
    let pending: Vec<_> = inner.pending.lock().drain().collect();
    for (_, tx) in pending {
        let _ = tx.send(Err(CallError::Closed(reason.clone())));
    }
    let _ = incoming.send(Incoming::Closed(reason));
}

/// One end of a connection and what arrives at it.
pub type End = (Connection, crossbeam_channel::Receiver<Incoming>);

/// A pair of in-process pipes playing both ends (tests, and an in-process
/// extension if one is ever wanted): (host side, extension side).
pub fn pair() -> std::io::Result<(End, End)> {
    let (host_rx, ext_tx) = std::io::pipe()?;
    let (ext_rx, host_tx) = std::io::pipe()?;
    let (host, host_in, _) = Connection::new(Box::new(host_rx), Box::new(host_tx));
    let (ext, ext_in, _) = Connection::new(Box::new(ext_rx), Box::new(ext_tx));
    Ok(((host, host_in), (ext, ext_in)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn next(rx: &crossbeam_channel::Receiver<Incoming>) -> Incoming {
        rx.recv_timeout(Duration::from_secs(5)).expect("a message")
    }

    #[test]
    fn requests_go_both_ways_with_attachments() {
        let ((host, host_in), (ext, ext_in)) = pair().unwrap();
        // the extension answers the host's hello
        let answer = std::thread::spawn(move || {
            let Incoming::Request { id, method, .. } = next(&ext_in) else {
                panic!("a request")
            };
            assert_eq!(method, "extension.hello");
            ext.respond(id, json!({"name": "Test"}), &[]).unwrap();
            // and asks the host for the mesh
            let reply = ext
                .call_blocking("part.mesh", json!({"session": 1}))
                .unwrap();
            let att = cad_protocol::attachments::Attachments::new(&reply.metas, &reply.attachments);
            att.vec3s("positions").unwrap()
        });
        let hello = host.call_blocking("extension.hello", json!({})).unwrap();
        assert_eq!(hello.result["name"], "Test");
        let Incoming::Request { id, method, params } = next(&host_in) else {
            panic!("a request")
        };
        assert_eq!(
            (method.as_str(), params["session"].as_u64()),
            ("part.mesh", Some(1))
        );
        let positions = [0.0f32, 1.0, 2.0, 3.0, 4.0, 5.0];
        host.respond(id, json!({}), &[Outgoing::f32s("positions", &positions, 3)])
            .unwrap();
        assert_eq!(
            answer.join().unwrap(),
            vec![[0.0, 1.0, 2.0], [3.0, 4.0, 5.0]]
        );
    }

    #[test]
    fn errors_and_events_arrive() {
        let ((host, host_in), (ext, ext_in)) = pair().unwrap();
        let t = std::thread::spawn(move || {
            let Incoming::Request { id, .. } = next(&ext_in) else {
                panic!()
            };
            ext.notify("mode.view", json!({"session": 2}), &[]).unwrap();
            ext.respond_error(
                id,
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim("Speed must be above zero"),
            )
            .unwrap();
        });
        let e = host.call_blocking("mode.input", json!({})).unwrap_err();
        assert_eq!(e.human(), "Speed must be above zero");
        assert_eq!(e.detail(), None);
        let Incoming::Event { event, params, .. } = next(&host_in) else {
            panic!()
        };
        assert_eq!(
            (event.as_str(), params["session"].as_u64()),
            ("mode.view", Some(2))
        );
        t.join().unwrap();
    }

    /// A bug in the extension is a sentence, what Python
    /// said behind Details; one sent without Details is taken as a bug's.
    #[test]
    fn a_bug_is_a_sentence_and_python_is_the_detail() {
        let flow = CallError::Rpc(RpcError {
            code: ErrorCode::Internal,
            message: "Flow could not do that".into(),
            data: Some(json!({"raw": "AttributeError: 'NoneType' object has no attribute 'get'"})),
            text: None,
        });
        assert_eq!(flow.human(), "Flow could not do that");
        assert_eq!(
            flow.detail().as_deref(),
            Some("AttributeError: 'NoneType' object has no attribute 'get'")
        );
        let bare = CallError::Rpc(RpcError {
            code: ErrorCode::Internal,
            message: "'NoneType' object has no attribute 'get'".into(),
            data: None,
            text: None,
        });
        assert_eq!(bare.human(), "The extension could not do that");
        assert_eq!(
            bare.detail().as_deref(),
            Some("'NoneType' object has no attribute 'get'")
        );
    }

    #[test]
    fn a_closed_peer_fails_what_waits_and_says_so() {
        let ((host, host_in), (ext, ext_in)) = pair().unwrap();
        let waiting = host.call("mode.action", json!({}));
        // the extension reads the request and dies without answering
        let Incoming::Request { .. } = next(&ext_in) else {
            panic!()
        };
        drop(ext);
        drop(ext_in);
        let e = futures::executor::block_on(waiting).unwrap_err();
        assert!(matches!(e, CallError::Closed(_)), "{e}");
        assert!(matches!(next(&host_in), Incoming::Closed(_)));
        assert!(host.is_closed());
        assert!(matches!(
            host.call_blocking("mode.action", json!({})),
            Err(CallError::Closed(_))
        ));
    }
}
