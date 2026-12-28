//! Request/response multiplexing over one frame transport.

use crate::error::KernelError;
use crate::transport::{FrameReader, FrameWriter};
use cad_protocol::envelope::{AttachmentMeta, Envelope, ErrorCode, RpcError};
use cad_words::kernel::client as words;
use futures::channel::oneshot;
use log::{debug, warn};
use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};

/// Successful reply: the JSON result plus attachment buffers in header order.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub result: Value,
    pub attachment_metas: Vec<AttachmentMeta>,
    pub attachments: Vec<Vec<u8>>,
}

impl Reply {
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T, KernelError> {
        Ok(serde_json::from_value(self.result.clone())?)
    }
}

/// Unsolicited traffic from the kernel, delivered on the events channel.
#[derive(Clone, Debug)]
pub enum KernelMessage {
    Event {
        event: String,
        params: Value,
        /// The attachments' table (names, types, shapes), as the header
        /// declares them, and their bytes in that order.
        attachment_metas: Vec<AttachmentMeta>,
        attachments: Vec<Vec<u8>>,
    },
    /// The reader thread hit EOF or an error; the client is dead.
    Disconnected(String),
}

/// The requests waiting for their answers, by id: each with its method,
/// for the log when the engine answers with an error.
type Pending = HashMap<u64, (String, oneshot::Sender<Result<Reply, KernelError>>)>;

/// Why a request fails that is made after the connection closed: it never
/// reached the engine (`KernelError::never_reached`).
pub(crate) const CLOSED: &str = "client closed";

struct Inner {
    writer: Mutex<Box<dyn FrameWriter>>,
    pending: Mutex<Pending>,
    next_id: AtomicU64,
    closed: AtomicBool,
    events: crossbeam_channel::Sender<KernelMessage>,
    /// The meshes this engine has sent, by key.
    meshes: Mutex<crate::meshes::MeshCache>,
}

/// The connection as the clients hold it: once the last of them is
/// dropped its writer goes, so the engine reads the end of its input and
/// stops, and the reader thread with it. The reader holds `Inner` and not
/// this, or each kept the other open, a thread, a pipe and an engine left
/// running for every client dropped.
struct Open(Arc<Inner>);

impl Drop for Open {
    fn drop(&mut self) {
        *self.0.writer.lock() = Box::new(Gone);
    }
}

/// The writer of a connection no client holds.
struct Gone;

impl FrameWriter for Gone {
    fn write(
        &mut self,
        _: &Envelope,
        _: &[&[u8]],
    ) -> Result<(), cad_protocol::framing::FrameError> {
        Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, CLOSED).into())
    }
}

/// Cheap to clone; all clones share the connection, which closes when
/// the last is dropped.
#[derive(Clone)]
pub struct KernelClient {
    inner: Arc<Inner>,
    open: Arc<Open>,
    /// Where each request goes when this client fronts several engines: none sends them all down its own connection.
    route: Option<Arc<dyn Route>>,
}

/// Picks the engine a request goes to, for a client fronting several: the one holding the document it names, the one a new
/// document goes to. `None` keeps it on the client's own connection.
pub trait Route: Send + Sync {
    fn engine_for(&self, method: &str, params: &Value) -> Option<KernelClient>;
    /// Whether an engine behind it that holds documents has stopped: the
    /// client fronting them all is closed then too.
    fn any_closed(&self) -> bool {
        false
    }
}

impl KernelClient {
    /// Starts the reader thread. Returns the client and the channel on which
    /// events (and the final `Disconnected`) arrive.
    pub fn new(
        reader: Box<dyn FrameReader>,
        writer: Box<dyn FrameWriter>,
    ) -> (
        Self,
        crossbeam_channel::Receiver<KernelMessage>,
        JoinHandle<()>,
    ) {
        let (events_tx, events_rx) = crossbeam_channel::unbounded();
        let inner = Arc::new(Inner {
            writer: Mutex::new(writer),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            events: events_tx,
            meshes: Mutex::new(Default::default()),
        });
        let handle = {
            let inner = Arc::clone(&inner);
            thread::Builder::new()
                .name("cad-kernel-reader".into())
                .spawn(move || reader_loop(reader, inner))
                .expect("spawn kernel reader thread")
        };
        let open = Arc::new(Open(Arc::clone(&inner)));
        (
            Self {
                inner,
                open,
                route: None,
            },
            events_rx,
            handle,
        )
    }

    /// The meshes this engine has sent, kept by key (`shape_tessellate`).
    pub(crate) fn meshes(&self) -> parking_lot::MutexGuard<'_, crate::meshes::MeshCache> {
        self.inner.meshes.lock()
    }

    /// A client fronting several engines is closed while one of them that
    /// holds documents is: its own connection is only the first engine's,
    /// which another may have taken the place of.
    pub fn is_closed(&self) -> bool {
        match &self.route {
            Some(route) => route.any_closed(),
            None => self.inner.closed.load(Ordering::SeqCst),
        }
    }

    /// Sends a request. The returned future resolves when the kernel answers.
    pub fn call(
        &self,
        method: &str,
        params: impl Serialize,
    ) -> impl Future<Output = Result<Reply, KernelError>> + Send + 'static {
        self.call_with_attachments(method, params, Vec::new(), &[])
    }

    /// This client fronting several engines: each request goes where
    /// `route` says, the meshes kept here for all of them
    /// (their keys are each engine's own).
    pub fn routed(&self, route: Arc<dyn Route>) -> KernelClient {
        KernelClient {
            inner: Arc::clone(&self.inner),
            open: Arc::clone(&self.open),
            route: Some(route),
        }
    }

    /// Whether two clients talk to the same engine.
    pub fn same_engine(&self, other: &KernelClient) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn call_with_attachments(
        &self,
        method: &str,
        params: impl Serialize,
        attachment_metas: Vec<AttachmentMeta>,
        attachments: &[&[u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Reply, KernelError>> + Send + 'static>> {
        if let Some(route) = &self.route {
            let value = match serde_json::to_value(params) {
                Ok(v) => v,
                Err(e) => return Box::pin(async move { Err(KernelError::Serde(e)) }),
            };
            if let Some(engine) = route.engine_for(method, &value)
                && !engine.same_engine(self)
            {
                return engine.call_with_attachments(method, value, attachment_metas, attachments);
            }
            return Box::pin(self.own_call(method, value, attachment_metas, attachments));
        }
        Box::pin(self.own_call(method, params, attachment_metas, attachments))
    }

    fn own_call(
        &self,
        method: &str,
        params: impl Serialize,
        attachment_metas: Vec<AttachmentMeta>,
        attachments: &[&[u8]],
    ) -> impl Future<Output = Result<Reply, KernelError>> + Send + 'static {
        let (tx, rx) = oneshot::channel();
        let early: Option<KernelError> = (|| {
            if self.inner.closed.load(Ordering::SeqCst) {
                return Some(KernelError::Disconnected(CLOSED.into()));
            }
            let params = match serde_json::to_value(params) {
                Ok(v) => v,
                Err(e) => return Some(KernelError::Serde(e)),
            };
            let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
            self.inner
                .pending
                .lock()
                .insert(id, (method.to_owned(), tx));
            let envelope = Envelope::Request {
                id,
                method: method.to_owned(),
                params,
                attachments: attachment_metas,
            };
            debug!("-> {method} #{id}");
            if let Err(e) = self.inner.writer.lock().write(&envelope, attachments) {
                self.inner.pending.lock().remove(&id);
                return Some(KernelError::Transport(e));
            }
            None
        })();
        async move {
            if let Some(err) = early {
                return Err(err);
            }
            match rx.await {
                Ok(result) => result,
                Err(_canceled) => Err(KernelError::Disconnected(
                    words::REPLY_CHANNEL_DROPPED.text().into(),
                )),
            }
        }
    }

    /// Sends `method` and does not wait for its answer (which is dropped
    /// when it comes): `kernel.stop`, sent from the UI thread while a
    /// worker waits on the request it stops.
    pub fn send(&self, method: &str, params: impl Serialize) {
        // the request is written now; the future only waits for the reply
        drop(self.call(method, params));
    }

    /// Convenience for tests and CLI tools; never call from a UI thread.
    pub fn call_blocking(
        &self,
        method: &str,
        params: impl Serialize,
    ) -> Result<Reply, KernelError> {
        futures::executor::block_on(self.call(method, params))
    }

    /// Typed call: serialises `params`, deserialises `result`.
    pub fn call_typed<R: DeserializeOwned + Send + 'static>(
        &self,
        method: &str,
        params: impl Serialize,
    ) -> impl Future<Output = Result<R, KernelError>> + Send + 'static {
        let fut = self.call(method, params);
        async move { fut.await?.parse::<R>() }
    }
}

/// The level an error the engine answered is logged at:
/// an exception it did not foresee (its traceback with it, which its own
/// record on stderr has) or a request it could not read is an error;
/// a refusal in the app's words (a profile that does not close, a value
/// out of range) is what the user was told, Info; a stop asked for,
/// Debug.
pub fn error_level(error: &RpcError) -> log::Level {
    let unforeseen = error
        .data
        .as_ref()
        .is_some_and(|d| d.get("traceback").is_some());
    match error.code {
        ErrorCode::ParseError
        | ErrorCode::InvalidRequest
        | ErrorCode::MethodNotFound
        | ErrorCode::Internal
        | ErrorCode::Unknown(_) => log::Level::Error,
        _ if unforeseen => log::Level::Error,
        ErrorCode::Stopped => log::Level::Debug,
        _ => log::Level::Info,
    }
}

fn reader_loop(mut reader: Box<dyn FrameReader>, inner: Arc<Inner>) {
    let reason = loop {
        let frame = match reader.read() {
            Ok(frame) => frame,
            Err(e) => break e.to_string(),
        };
        match frame.envelope {
            Envelope::Response {
                id,
                result,
                attachments,
            } => {
                debug!("<- reply #{id}");
                if let Some((_, tx)) = inner.pending.lock().remove(&id) {
                    let _ = tx.send(Ok(Reply {
                        result,
                        attachment_metas: attachments,
                        attachments: frame.attachments,
                    }));
                } else {
                    warn!("reply for unknown request #{id}");
                }
            }
            Envelope::Error { id, error } => {
                let waiting = inner.pending.lock().remove(&id);
                let method = waiting.as_ref().map_or("?", |(m, _)| m.as_str());
                log::log!(
                    error_level(&error),
                    "<- {method} #{id} failed: {error}{}",
                    error
                        .data
                        .as_ref()
                        .and_then(|d| d.get("raw"))
                        .and_then(Value::as_str)
                        .map(|raw| format!(" ({raw})"))
                        .unwrap_or_default()
                );
                if let Some((_, tx)) = waiting {
                    let _ = tx.send(Err(KernelError::Rpc(error)));
                }
            }
            Envelope::Event {
                event,
                params,
                attachments,
            } => {
                let _ = inner.events.send(KernelMessage::Event {
                    event,
                    params,
                    attachment_metas: attachments,
                    attachments: frame.attachments,
                });
            }
            Envelope::Request { method, .. } => {
                warn!("kernel sent a request ({method}); ignoring");
            }
        }
    };
    inner.closed.store(true, Ordering::SeqCst);
    let pending: Vec<_> = inner.pending.lock().drain().collect();
    for (_, (_, tx)) in pending {
        let _ = tx.send(Err(KernelError::Disconnected(reason.clone())));
    }
    let _ = inner.events.send(KernelMessage::Disconnected(reason));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What goes in the log at the default level (Error)
    /// is what went wrong in the engine, not what the user was refused.
    #[test]
    fn an_unforeseen_failure_is_an_error_a_refusal_is_not() {
        let error = |code, data| RpcError {
            code,
            message: "m".into(),
            data,
            text: None,
        };
        let crashed = error(
            ErrorCode::KernelError,
            Some(json!({ "raw": "x", "traceback": "Traceback…" })),
        );
        assert_eq!(error_level(&crashed), log::Level::Error);
        let refused = error(ErrorCode::InvalidParams, Some(json!({ "raw": "x" })));
        assert_eq!(error_level(&refused), log::Level::Info);
        let unreadable = error(ErrorCode::MethodNotFound, None);
        assert_eq!(error_level(&unreadable), log::Level::Error);
        assert_eq!(
            error_level(&error(ErrorCode::Stopped, None)),
            log::Level::Debug
        );
    }
}
