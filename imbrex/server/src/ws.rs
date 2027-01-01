//! The app's connection (`GET /v1/ws`, `pdm_protocol::wire`): its
//! calls answered on it, and every event its caller may hear told on it, in
//! order, from the `since` it asked for.
//!
//! One writer sends everything the connection says; each call runs on its
//! own, so a slow one holds up none of the others. A connection hears its
//! own computer signed out and ends after telling it. It pings every half
//! minute, so a connection whose other end vanished is found out.

use crate::AppState;
use crate::auth::Caller;
use crate::events::{self, Stored, Viewer};
use crate::http::Query;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use pdm_protocol::wire::{ClientFrame, ServerFrame};
use pdm_protocol::{ApiError, ErrorCode, Event, PROTOCOL};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

const PING: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
pub struct Since {
    /// The last event the client heard; the ones after it are told first.
    since: Option<u64>,
}

pub async fn upgrade(
    State(s): State<AppState>,
    caller: Caller,
    Query(q): Query<Since>,
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    keep_running(&s, &caller, &headers);
    ws.on_upgrade(move |socket| connection(s, caller, q.since, socket))
}

/// What the computer says it runs, kept on its device for the admins;
/// an app before says nothing, and is left as it
/// was. Off the connection's way: it never holds it up.
fn keep_running(s: &AppState, caller: &Caller, headers: &axum::http::HeaderMap) {
    use pdm_protocol::running;
    let said = |k: &str| {
        headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let Some(version) = said(running::VERSION) else {
        return;
    };
    let version: String = version.chars().take(64).collect();
    let link: Option<String> = said(running::LINK).map(|l| l.chars().take(64).collect());
    let built: Option<i64> = said(running::BUILT).and_then(|b| b.parse().ok());
    let speaks: Vec<i32> = said(running::SPEAKS)
        .map(|l| {
            l.split(',')
                .filter_map(|n| n.trim().parse().ok())
                .take(16)
                .collect()
        })
        .unwrap_or_default();
    let (pool, device) = (s.pool.clone(), caller.device);
    tokio::spawn(async move {
        let kept = sqlx::query(
            "update devices set app_version = $2,
                    app_built_at = to_timestamp($3::float8 / 1000), speaks = $4,
                    link_version = $5
              where id = $1",
        )
        .bind(device.0)
        .bind(&version)
        .bind(built.map(|b| b as f64))
        .bind(&speaks)
        .bind(&link)
        .execute(&pool)
        .await;
        if let Err(e) = kept {
            log::warn!("what a computer runs was not kept: {e}");
        }
    });
}

/// Whether the connection goes on after telling an event.
#[derive(PartialEq)]
enum Flow {
    Go,
    Stop,
}

async fn connection(s: AppState, caller: Caller, since: Option<u64>, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (out, mut outgoing) = mpsc::channel::<Message>(256);
    let writer = tokio::spawn(async move {
        while let Some(m) = outgoing.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    // listening before reading where the events are, so none falls between
    let mut live = s.hub.subscribe();
    let mut updates = s.updates.subscribe();
    let (mut viewer, latest, oldest) = match tokio::try_join!(
        Viewer::load(&s.pool, &caller),
        events::latest(&s.pool),
        events::oldest(&s.pool)
    ) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("a connection could not start: {e}");
            return;
        }
    };
    let mut last = latest.max(since.unwrap_or(0));
    let welcome = ServerFrame::Welcome {
        protocol: PROTOCOL,
        seq: latest,
        oldest,
    };
    let mut flow = send(&out, &welcome).await;
    updates.mark_unchanged();
    if let Some(u) = s.updates.running().filter(|_| flow == Flow::Go) {
        flow = send(&out, &ServerFrame::Updating(u)).await;
    }
    if let Some(since) = since.filter(|_| flow == Flow::Go) {
        flow = catch_up(&s, &out, &mut viewer, &caller, since, Some(latest)).await;
    }

    let mut ping = tokio::time::interval(PING);
    ping.tick().await;
    while flow == Flow::Go {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    let (s, caller, out) = (s.clone(), caller.clone(), out.clone());
                    tokio::spawn(async move {
                        let frame = answer(&s, &caller, text.as_str()).await;
                        send(&out, &frame).await;
                    });
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            e = live.recv() => match e {
                Ok(e) if e.happened.seq > last => {
                    last = e.happened.seq;
                    flow = tell(&out, &mut viewer, &caller, &e).await;
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // fell behind the broadcast: the table has it all
                    let upto = events::latest(&s.pool).await.unwrap_or(last);
                    flow = catch_up(&s, &out, &mut viewer, &caller, last, Some(upto)).await;
                    last = last.max(upto);
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            Ok(()) = updates.changed() => {
                let now = updates.borrow_and_update().clone();
                if let Some(u) = now {
                    flow = send(&out, &ServerFrame::Updating(u)).await;
                }
            }
            _ = ping.tick() => {
                if out.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }
    // what was said goes out (a computer told it is signed out), then the
    // connection closes
    drop(out);
    let _ = tokio::time::timeout(Duration::from_secs(1), writer).await;
}

/// The events after `after` (up to `upto`) the caller may hear.
async fn catch_up(
    s: &AppState,
    out: &mpsc::Sender<Message>,
    viewer: &mut Viewer,
    caller: &Caller,
    after: u64,
    upto: Option<u64>,
) -> Flow {
    match events::read(&s.pool, Some(caller.org.0), after, upto).await {
        Ok(missed) => {
            for e in &missed {
                if tell(out, viewer, caller, e).await == Flow::Stop {
                    return Flow::Stop;
                }
            }
            Flow::Go
        }
        Err(e) => {
            log::warn!("a connection could not read the events it missed: {e}");
            Flow::Stop
        }
    }
}

/// Tells `e` if the caller may hear it; stops after telling this computer
/// it is signed out.
async fn tell(
    out: &mpsc::Sender<Message>,
    viewer: &mut Viewer,
    caller: &Caller,
    e: &Stored,
) -> Flow {
    if !viewer.hears(e) {
        return Flow::Go;
    }
    if send(out, &ServerFrame::Event(e.happened.clone())).await == Flow::Stop {
        return Flow::Stop;
    }
    match &e.happened.event {
        Event::DeviceRevoked { device, .. } if *device == caller.device => Flow::Stop,
        _ => Flow::Go,
    }
}

/// A call's answer, or why the frame was not one.
async fn answer(s: &AppState, caller: &Caller, text: &str) -> ServerFrame {
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return bad_frame(0, format!("The message is not valid JSON: {e}")),
    };
    let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
    match serde_json::from_value(value) {
        Ok(ClientFrame::Call { id, method, params }) => {
            match crate::dispatch::call(s, caller, &method, params).await {
                Ok(result) => ServerFrame::Result { id, result },
                Err(f) => ServerFrame::Error {
                    id,
                    error: f.into_api_error(),
                },
            }
        }
        Err(e) => bad_frame(
            id,
            format!("The server does not recognise that message: {e}"),
        ),
    }
}

fn bad_frame(id: u64, message: String) -> ServerFrame {
    ServerFrame::Error {
        id,
        error: ApiError {
            code: ErrorCode::Invalid,
            message,
            lock: None,
        },
    }
}

async fn send(out: &mpsc::Sender<Message>, frame: &ServerFrame) -> Flow {
    let Ok(text) = serde_json::to_string(frame) else {
        log::error!("a frame did not write");
        return Flow::Go;
    };
    match out.send(Message::Text(text.into())).await {
        Ok(()) => Flow::Go,
        Err(_) => Flow::Stop,
    }
}
