//! The WebSocket to the server (`GET /v1/ws`, `pdm_protocol::wire`),
//! the app's one channel: methods called by name and answered in any
//! order, events heard on the same connection, numbered.
//!
//! The connection keeps itself. Dropped (the network, the server
//! restarting, a laptop asleep) or silent past [`SILENT`] (the server pings
//! every 30 s), it tries again, sooner first, and comes back with `?since=`
//! the last event it heard, so nothing is missed. While it is down a call
//! fails at once ([`Error::Offline`]) rather than waiting to be sent late:
//! a lock taken minutes after the click is worse than an error, and a call
//! whose caller stopped waiting is never sent. A token the server refuses
//! ends it ([`Heard::SignedOut`]).

use crate::{Error, Result};
use cad_words::pdm_client::conn as words;
use futures::{SinkExt, StreamExt};
use pdm_protocol::Method;
use pdm_protocol::wire::{ClientFrame, ServerFrame};
use pdm_protocol::{Happened, PROTOCOL, running};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

/// How long a call waits for its answer.
pub const CALL: Duration = Duration::from_secs(30);
/// Heard nothing for this long, the connection is taken for dead.
pub const SILENT: Duration = Duration::from_secs(75);
const HANDSHAKE: Duration = Duration::from_secs(10);
const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(15);

/// Where a PDM server is, as Settings keeps it: `https://host` for one
/// on the internet (behind Caddy), `http://host:port`
/// for this computer's or one on a private network ([`crate::tls`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Server {
    host: String,
    port: u16,
    tls: bool,
}

impl Server {
    pub fn parse(url: &str) -> Result<Server> {
        let bad = |why: &str| Error::BadAddress(format!("{url}: {why}"));
        let uri: tungstenite::http::Uri = url
            .trim()
            .parse()
            .map_err(|_| bad(words::NOT_AN_ADDRESS.text()))?;
        let tls = match uri.scheme_str() {
            Some("http") => false,
            Some("https") => true,
            _ => return Err(bad(words::IT_STARTS_HTTPS_OR_HTTP.text())),
        };
        let host = uri
            .host()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| bad(words::NO_HOST.text()))?;
        Ok(Server {
            host: host.to_string(),
            port: uri.port_u16().unwrap_or(if tls { 443 } else { 80 }),
            tls,
        })
    }

    /// `host:port`, as a request's `Host` says.
    pub fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// The host as a socket address takes it (an IPv6 address unbracketed).
    pub(crate) fn host(&self) -> &str {
        self.host.trim_start_matches('[').trim_end_matches(']')
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Whether it is reached over TLS (`https://`).
    pub fn tls(&self) -> bool {
        self.tls
    }

    fn ws(&self, since: Option<u64>) -> String {
        let scheme = if self.tls { "wss" } else { "ws" };
        let mut url = format!("{scheme}://{}/v1/ws", self.authority());
        if let Some(n) = since {
            url.push_str(&format!("?since={n}"));
        }
        url
    }
}

/// What the connection hears, in order.
// lives only from being heard to being told: its size costs nothing worth a
// box (as `wire::ServerFrame`)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// Connected; `seq` is the server's latest event then, `protocol` the
    /// API version it speaks. Events missed while down follow.
    Up {
        seq: u64,
        protocol: u32,
        /// Events it missed while down were pruned by the server: what it holds
        /// is looked at again.
        missed: bool,
    },
    /// Dropped, or not reached; it keeps trying.
    Down {
        why: String,
    },
    Event(Happened),
    /// The server is being updated, or was.
    Updating(pdm_protocol::ServerUpdate),
    /// The server refused the token: signed out, or this computer was.
    /// The connection has ended.
    SignedOut,
}

type Answer = oneshot::Sender<Result<Value>>;

#[derive(Default)]
struct Shared {
    next: AtomicU64,
    up: AtomicBool,
    waiting: Mutex<HashMap<u64, Answer>>,
}

impl Shared {
    fn answer(&self, id: u64, a: Result<Value>) {
        let tx = self.waiting.lock().expect("calls waiting").remove(&id);
        if let Some(tx) = tx {
            let _ = tx.send(a);
        }
    }

    fn is_waiting(&self, id: u64) -> bool {
        self.waiting
            .lock()
            .expect("calls waiting")
            .contains_key(&id)
    }

    fn fail_all(&self, why: &str) {
        let all: Vec<Answer> = self
            .waiting
            .lock()
            .expect("calls waiting")
            .drain()
            .map(|(_, tx)| tx)
            .collect();
        for tx in all {
            let _ = tx.send(Err(Error::Offline(why.to_string())));
        }
    }
}

/// The connection; dropped, it closes.
pub struct Conn {
    calls: mpsc::UnboundedSender<(u64, String)>,
    shared: Arc<Shared>,
}

impl Conn {
    /// Connects to `server` as `token` and keeps connected, hearing events
    /// after `since` (none: from now). `app` is the app's version, told to
    /// the server as it connects. Needs a tokio runtime.
    pub fn open(
        server: Server,
        token: String,
        app: String,
        since: Option<u64>,
    ) -> (Conn, mpsc::UnboundedReceiver<Heard>) {
        let (calls, calls_rx) = mpsc::unbounded_channel();
        let (heard, heard_rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared::default());
        tokio::spawn(keep(
            server,
            token,
            app,
            since,
            calls_rx,
            heard,
            shared.clone(),
        ));
        (Conn { calls, shared }, heard_rx)
    }

    /// Whether it is connected now.
    pub fn is_up(&self) -> bool {
        self.shared.up.load(Ordering::SeqCst)
    }

    /// Calls `M` and waits for its answer.
    pub async fn call<M: Method>(&self, params: &M::Params) -> Result<M::Result> {
        let params = serde_json::to_value(params).map_err(|e| Error::Protocol(e.to_string()))?;
        let answer = self.call_named(M::NAME, params).await?;
        serde_json::from_value(answer).map_err(|e| Error::Protocol(format!("{}: {e}", M::NAME)))
    }

    /// Calls the method named `method` with `params` as they are, and
    /// answers its result as it is: Imbrex Link's program, which calls for
    /// the app by name.
    pub async fn call_named(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value> {
        if !self.is_up() {
            return Err(Error::Offline(words::NOT_CONNECTED.text().into()));
        }
        let id = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let frame = serde_json::to_string(&ClientFrame::Call {
            id,
            method: method.to_owned(),
            params,
        })
        .map_err(|e| Error::Protocol(e.to_string()))?;
        let (tx, rx) = oneshot::channel();
        self.shared
            .waiting
            .lock()
            .expect("calls waiting")
            .insert(id, tx);
        if self.calls.send((id, frame)).is_err() {
            self.shared.answer(id, Err(Error::Offline("closed".into())));
        }
        let answer = match tokio::time::timeout(CALL, rx).await {
            Ok(Ok(a)) => a,
            Ok(Err(_)) => Err(Error::Offline(words::THE_CONNECTION_ENDED.text().into())),
            Err(_) => {
                self.shared
                    .waiting
                    .lock()
                    .expect("calls waiting")
                    .remove(&id);
                Err(Error::Timeout(
                    words::method_within_as_secs_s(CALL.as_secs(), method).to_string(),
                ))
            }
        }?;
        Ok(answer)
    }
}

enum End {
    ClientGone,
    Dropped(String),
}

enum Refused {
    Token,
    Other(String),
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn keep(
    server: Server,
    token: String,
    app: String,
    mut since: Option<u64>,
    mut calls: mpsc::UnboundedReceiver<(u64, String)>,
    heard: mpsc::UnboundedSender<Heard>,
    shared: Arc<Shared>,
) {
    let mut wait = FIRST_WAIT;
    // told once per outage, not per try
    let mut told_down = false;
    loop {
        let ws = match tokio::time::timeout(HANDSHAKE, connect(&server, &token, &app, since)).await
        {
            Ok(Ok(ws)) => ws,
            Ok(Err(Refused::Token)) => {
                let _ = heard.send(Heard::SignedOut);
                return;
            }
            failed => {
                let why = match failed {
                    Ok(Err(Refused::Other(why))) => why,
                    _ => words::THE_SERVER_DID_NOT_ANSWER.text().into(),
                };
                if !told_down {
                    let _ = heard.send(Heard::Down { why });
                    told_down = true;
                }
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    call = calls.recv() => match call {
                        None => return,
                        // raced the drop: its caller hears now
                        Some((id, _)) => shared.answer(id, Err(Error::Offline(words::NOT_CONNECTED.text().into()))),
                    },
                }
                wait = (wait * 2).min(LONGEST_WAIT);
                continue;
            }
        };
        wait = FIRST_WAIT;
        let end = serve(ws, &mut since, &mut calls, &heard, &shared).await;
        shared.up.store(false, Ordering::SeqCst);
        shared.fail_all(words::THE_CONNECTION_DROPPED.text());
        match end {
            End::ClientGone => return,
            End::Dropped(why) => {
                let _ = heard.send(Heard::Down { why });
                told_down = true;
            }
        }
    }
}

async fn connect(
    server: &Server,
    token: &str,
    app: &str,
    since: Option<u64>,
) -> std::result::Result<Ws, Refused> {
    let mut req = server
        .ws(since)
        .into_client_request()
        .map_err(|e| Refused::Other(e.to_string()))?;
    let bearer = format!("Bearer {token}")
        .parse()
        .map_err(|_| Refused::Token)?;
    req.headers_mut().insert("authorization", bearer);
    // what this app runs, for the admins: its
    // version, its Imbrex Link's, and when its program was built
    let said = [
        (running::VERSION, app.to_owned()),
        (running::LINK, crate::LINK_VERSION.to_owned()),
        (running::SPEAKS, PROTOCOL.to_string()),
        (
            running::BUILT,
            program_built_ms()
                .map(|ms| ms.to_string())
                .unwrap_or_default(),
        ),
    ];
    for (k, v) in said {
        if let Ok(v) = v.parse() {
            req.headers_mut().insert(k, v);
        }
    }
    // a token goes over plain http only to a private address
    crate::tls::check_plain(server)
        .await
        .map_err(|e| Refused::Other(e.to_string()))?;
    let tls = tokio_tungstenite::Connector::Rustls(crate::tls::config());
    match tokio_tungstenite::connect_async_tls_with_config(req, None, false, Some(tls)).await {
        Ok((ws, _)) => Ok(ws),
        Err(tungstenite::Error::Http(resp)) if resp.status() == 401 => Err(Refused::Token),
        Err(tungstenite::Error::Http(resp)) => Err(Refused::Other(
            words::the_server_answered_status(&resp.status()).to_string(),
        )),
        Err(e) => Err(Refused::Other(e.to_string())),
    }
}

/// When this program's file was written (built), in milliseconds since
/// 1970: what tells two builds of one version apart.
fn program_built_ms() -> Option<u64> {
    let modified = std::fs::metadata(std::env::current_exe().ok()?)
        .ok()?
        .modified()
        .ok()?;
    let ms = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    u64::try_from(ms).ok()
}

async fn serve(
    ws: Ws,
    since: &mut Option<u64>,
    calls: &mut mpsc::UnboundedReceiver<(u64, String)>,
    heard: &mpsc::UnboundedSender<Heard>,
    shared: &Shared,
) -> End {
    let (mut sink, mut stream) = ws.split();
    let mut check = tokio::time::interval(SILENT / 5);
    let mut last = Instant::now();
    loop {
        tokio::select! {
            msg = stream.next() => {
                last = Instant::now();
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(_))) | None => {
                        return End::Dropped(words::THE_SERVER_CLOSED_THE_CONNECTION.text().into());
                    }
                    Some(Err(e)) => return End::Dropped(e.to_string()),
                    // pings: tungstenite answers them
                    Some(Ok(_)) => continue,
                };
                match serde_json::from_str::<ServerFrame>(text.as_str()) {
                    Ok(ServerFrame::Welcome { protocol, seq, oldest }) => {
                        if protocol != PROTOCOL {
                            log::warn!("the server speaks protocol {protocol}, this client {PROTOCOL}");
                        }
                        // the first event after the last one heard is gone
                        let missed = since.is_some_and(|n| oldest > n.saturating_add(1));
                        since.get_or_insert(seq);
                        shared.up.store(true, Ordering::SeqCst);
                        let _ = heard.send(Heard::Up { seq, protocol, missed });
                    }
                    Ok(ServerFrame::Result { id, result }) => shared.answer(id, Ok(result)),
                    Ok(ServerFrame::Error { id, error }) => shared.answer(id, Err(Error::Api(Box::new(error)))),
                    Ok(ServerFrame::Event(h)) => {
                        *since = Some(h.seq);
                        let _ = heard.send(Heard::Event(h));
                    }
                    Ok(ServerFrame::Updating(u)) => {
                        let _ = heard.send(Heard::Updating(u));
                    }
                    Err(e) => log::warn!("a frame from the server did not read: {e}"),
                }
            }
            call = calls.recv() => match call {
                None => {
                    let _ = sink.close().await;
                    return End::ClientGone;
                }
                Some((id, frame)) => {
                    if !shared.is_waiting(id) {
                        continue;
                    }
                    if let Err(e) = sink.send(Message::text(frame)).await {
                        return End::Dropped(e.to_string());
                    }
                }
            },
            _ = check.tick() => {
                if last.elapsed() > SILENT {
                    return End::Dropped(words::THE_SERVER_STOPPED_ANSWERING.text().into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_http_host_and_port() {
        let s = Server::parse("http://127.0.0.1:7341").unwrap();
        assert_eq!(s.authority(), "127.0.0.1:7341");
        assert_eq!(s.ws(Some(9)), "ws://127.0.0.1:7341/v1/ws?since=9");
        assert_eq!(Server::parse(" http://nas.local ").unwrap().port(), 80);
        let v6 = Server::parse("http://[::1]:7341").unwrap();
        assert_eq!((v6.host(), v6.authority().as_str()), ("::1", "[::1]:7341"));
        // a server on the internet, behind Caddy
        let tls = Server::parse("https://imbrex.example.com").unwrap();
        assert_eq!((tls.tls(), tls.port()), (true, 443));
        for bad in ["nas.local:7341", "ftp://nas", "http://"] {
            assert!(
                matches!(Server::parse(bad), Err(Error::BadAddress(_))),
                "{bad}"
            );
        }
    }
}
