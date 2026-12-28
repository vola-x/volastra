//! The API in-process on a throwaway Postgres (`pdm_testing`), a live
//! server for WebSockets, and the people and items most tests start from.
//! Without Postgres a test says it was skipped and passes nothing.

#![allow(dead_code)]

use axum::Router;
use axum::body::Body;
use axum::http::{Method as Verb, Request, StatusCode};
use futures::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use pdm_protocol::methods::SetRole as SetRoleMethod;
use pdm_protocol::wire::{ClientFrame, ServerFrame};
use pdm_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

pub const PASSWORD: &str = "correct horse battery";

/// A fresh, migrated database of its own, or none without Postgres
/// (`pdm_testing`).
pub async fn database() -> Option<PgPool> {
    pdm_testing::database(Path::new(env!("CARGO_TARGET_TMPDIR"))).await
}

/// The API in-process, on a database of its own.
pub struct Api {
    router: Router,
    pub pool: PgPool,
}

/// `let Some(api) = api!() else { return };`, saying why when it skips.
#[macro_export]
macro_rules! api {
    () => {
        match common::Api::new().await {
            Some(api) => Some(api),
            None => {
                eprintln!("skipped: no Postgres for the tests (see tests/common/mod.rs)");
                None
            }
        }
    };
}

impl Api {
    pub async fn new() -> Option<Api> {
        Some(Api::on(database().await?).await)
    }

    /// The API on `pool` (a database another `Api` made, connected as a
    /// test needs: every plan generic, say).
    pub async fn on(pool: PgPool) -> Api {
        let router = pdm_server::app(pool.clone())
            .await
            .expect("the server starts on its database");
        Api { router, pool }
    }

    /// One HTTP request; its status and its body as JSON (null when empty).
    pub async fn request(
        &self,
        verb: Verb,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(verb).uri(path);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()))
        };
        (status, value)
    }

    /// A plain HTTP request that must succeed, its answer read as `R`.
    pub async fn ok<R: DeserializeOwned>(
        &self,
        verb: Verb,
        path: &str,
        token: Option<&str>,
        body: impl Serialize,
    ) -> R {
        let body = serde_json::to_value(body).unwrap();
        let body = (!body.is_null()).then_some(body);
        let (status, value) = self.request(verb.clone(), path, token, body).await;
        assert!(
            status.is_success(),
            "{verb} {path} answered {status}: {value}"
        );
        serde_json::from_value(value.clone())
            .unwrap_or_else(|e| panic!("{verb} {path}: {e} in {value}"))
    }

    /// A plain HTTP request that must fail; its error.
    pub async fn err(
        &self,
        verb: Verb,
        path: &str,
        token: Option<&str>,
        body: impl Serialize,
    ) -> ApiError {
        let body = serde_json::to_value(body).unwrap();
        let body = (!body.is_null()).then_some(body);
        let (status, value) = self.request(verb.clone(), path, token, body).await;
        assert!(
            !status.is_success(),
            "{verb} {path} should have failed: {value}"
        );
        api_error(status, value, &format!("{verb} {path}"))
    }

    /// `M` called over HTTP as `s`, which must succeed.
    pub async fn m<M: Method>(&self, s: &Session, params: M::Params) -> M::Result {
        self.ok(
            Verb::POST,
            &format!("/v1/call/{}", M::NAME),
            Some(&s.token),
            params,
        )
        .await
    }

    /// `M` called over HTTP as `s`, which must fail; its error.
    pub async fn m_err<M: Method>(&self, s: &Session, params: M::Params) -> ApiError {
        self.err(
            Verb::POST,
            &format!("/v1/call/{}", M::NAME),
            Some(&s.token),
            params,
        )
        .await
    }

    /// The API on a real local port, for WebSockets: its address.
    pub async fn serve(&self) -> String {
        pdm_testing::serve_router(self.router.clone())
            .await
            .to_string()
    }
}

fn api_error(status: StatusCode, value: Value, what: &str) -> ApiError {
    let e: ApiError = serde_json::from_value(value.clone())
        .unwrap_or_else(|e| panic!("{what}: not an ApiError ({e}): {value}"));
    assert_eq!(status.as_u16(), e.code.status(), "{what}: {value}");
    e
}

// ------------------------------------------------------------------ people

pub async fn setup(api: &Api) -> Session {
    api.ok(
        Verb::POST,
        "/v1/setup",
        None,
        Setup {
            org_name: "Workshop".into(),
            email: "ada@example.com".into(),
            name: "Ada".into(),
            password: PASSWORD.into(),
            device_name: "Ada's laptop".into(),
            store_location: String::new(),
            secret: None,
        },
    )
    .await
}

pub async fn sign_in(api: &Api, email: &str, device: &str) -> Session {
    api.ok(
        Verb::POST,
        "/v1/sessions",
        None,
        SignIn {
            email: email.into(),
            password: PASSWORD.into(),
            device_name: device.into(),
        },
    )
    .await
}

/// A user, put in `project` with `role`, signed in on their computer.
pub async fn user(
    api: &Api,
    admin: &Session,
    name: &str,
    project: Option<(ProjectId, Role)>,
) -> Session {
    let email = format!("{}@example.com", name.to_lowercase());
    let u = api
        .m::<methods::AddUser>(
            admin,
            NewUser {
                email: email.clone(),
                name: name.into(),
                password: PASSWORD.into(),
                admin: false,
            },
        )
        .await;
    if let Some((p, role)) = project {
        api.m::<SetRoleMethod>(
            admin,
            SetRole {
                project: p,
                user: u.id,
                role,
            },
        )
        .await;
    }
    sign_in(api, &email, &format!("{name}'s computer")).await
}

/// An org, a project, its editors Bea and Cal and its viewer Dee.
pub struct World {
    pub api: Api,
    pub admin: Session,
    pub project: ProjectId,
    pub bea: Session,
    pub cal: Session,
    pub dee: Session,
}

pub async fn world() -> Option<World> {
    let api = Api::new().await;
    let Some(api) = api else {
        eprintln!("skipped: no Postgres for the tests (see tests/common/mod.rs)");
        return None;
    };
    let admin = setup(&api).await;
    let p = api
        .m::<methods::AddProject>(
            &admin,
            NewProject {
                name: "Brackets".into(),
            },
        )
        .await;
    let bea = user(&api, &admin, "Bea", Some((p.id, Role::Editor))).await;
    let cal = user(&api, &admin, "Cal", Some((p.id, Role::Editor))).await;
    let dee = user(&api, &admin, "Dee", Some((p.id, Role::Viewer))).await;
    Some(World {
        api,
        admin,
        project: p.id,
        bea,
        cal,
        dee,
    })
}

// ------------------------------------------------------------------ items

pub fn file(n: u8) -> FileRef {
    FileRef {
        sha256: format!("{}{n:02x}", "ab".repeat(31)),
        size: 1000 + n as u64,
    }
}

/// A manifest titled `title` with a part number of its own: an Add and every
/// commit are refused without one (PROTOCOL 20), and with one another item
/// holds, so each is unique.
pub fn manifest(title: &str) -> Manifest {
    Manifest {
        title: title.into(),
        part_number: Some(unique_number()),
        ..Default::default()
    }
}

/// A part number no other item has.
pub fn unique_number() -> String {
    // in eight letters no test searches for: a search for "6061" or "brack"
    // never finds it
    const LETTERS: &[u8; 8] = b"fjqvwxyz";
    let mut n = uuid::Uuid::now_v7().as_u128();
    let mut s = String::from("PN-");
    for _ in 0..43 {
        s.push(LETTERS[(n & 7) as usize] as char);
        n >>= 3;
    }
    s
}

pub fn first(m: Manifest, keep_lock: bool) -> Commit {
    Commit {
        merged: None,
        version: VersionId::new(),
        parent: None,
        file: file(1),
        manifest: m,
        message: "First".into(),
        keep_lock,
    }
}

pub fn new_item(project: ProjectId, kind: ItemKind, m: Manifest, keep_lock: bool) -> NewItem {
    NewItem {
        id: ItemId::new(),
        project,
        kind,
        branch: BranchId::new(),
        branch_name: "first".into(),
        copied_from: None,
        uid: None,
        first: first(m, keep_lock),
    }
}

pub async fn add_item(
    api: &Api,
    s: &Session,
    project: ProjectId,
    kind: ItemKind,
    m: Manifest,
    keep_lock: bool,
) -> Item {
    api.m::<methods::AddItem>(s, new_item(project, kind, m, keep_lock))
        .await
}

/// The next version on `branch` after `parent`.
pub fn next(branch: BranchId, parent: VersionId, m: Manifest, n: u8, keep_lock: bool) -> CommitTo {
    CommitTo {
        branch,
        commit: Commit {
            merged: None,
            version: VersionId::new(),
            parent: Some(parent),
            file: file(n),
            manifest: m,
            message: format!("Change {n}"),
            keep_lock,
        },
    }
}

/// The branch an item began with.
pub fn first_branch(item: &Item) -> &Branch {
    item.branches.iter().find(|b| b.from.is_none()).unwrap()
}

// ------------------------------------------------------------------ websocket

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A WebSocket connection, as the app holds one.
pub struct Conn {
    ws: Ws,
    next_id: u64,
    /// The latest event's number when it opened.
    pub welcome: u64,
    /// Events heard while waiting for an answer.
    heard: VecDeque<Happened>,
    /// Answers that came before they were waited for.
    answers: HashMap<u64, Result<Value, ApiError>>,
}

/// How long a test waits for a frame before it fails.
const WAIT: Duration = Duration::from_secs(5);

impl Conn {
    pub async fn open(addr: &str, s: &Session, since: Option<u64>) -> Conn {
        let since = since.map(|n| format!("?since={n}")).unwrap_or_default();
        let mut req = format!("ws://{addr}/v1/ws{since}")
            .into_client_request()
            .unwrap();
        req.headers_mut().insert(
            "authorization",
            format!("Bearer {}", s.token).parse().unwrap(),
        );
        let (ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .expect("the WebSocket opens");
        let mut c = Conn {
            ws,
            next_id: 1,
            welcome: 0,
            heard: VecDeque::new(),
            answers: HashMap::new(),
        };
        match c.frame().await {
            Some(ServerFrame::Welcome { protocol, seq, .. }) => {
                assert_eq!(protocol, PROTOCOL);
                c.welcome = seq;
            }
            other => panic!("the first frame is the welcome, not {other:?}"),
        }
        c
    }

    /// The next frame, none once the connection closed.
    pub async fn frame(&mut self) -> Option<ServerFrame> {
        self.frame_within(WAIT)
            .await
            .unwrap_or_else(|| panic!("no frame within {WAIT:?}"))
    }

    /// The next frame within `wait` (`Some(None)`: the connection closed),
    /// none if nothing came.
    pub async fn frame_within(&mut self, wait: Duration) -> Option<Option<ServerFrame>> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let msg = match tokio::time::timeout_at(deadline, self.ws.next()).await {
                Err(_) => return None,
                Ok(m) => m,
            };
            match msg {
                Some(Ok(Message::Text(t))) => {
                    return Some(Some(
                        serde_json::from_str(t.as_str())
                            .unwrap_or_else(|e| panic!("not a server frame ({e}): {t}")),
                    ));
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return Some(None),
                Some(Ok(_)) => continue,
            }
        }
    }

    /// The next event heard.
    pub async fn event(&mut self) -> Happened {
        if let Some(e) = self.heard.pop_front() {
            return e;
        }
        match self.frame().await {
            Some(ServerFrame::Event(e)) => e,
            Some(other) => panic!("an event was due, not {other:?}"),
            None => panic!("the connection closed while an event was due"),
        }
    }

    /// Whether nothing is heard within `wait`.
    pub async fn quiet_for(&mut self, wait: Duration) -> bool {
        self.heard.is_empty() && self.frame_within(wait).await.is_none()
    }

    /// Whether the connection closes (after any events still on their way,
    /// which are kept).
    pub async fn closes(&mut self) -> bool {
        loop {
            match self.frame_within(WAIT).await {
                Some(None) => return true,
                Some(Some(ServerFrame::Event(e))) => self.heard.push_back(e),
                Some(Some(_)) => {}
                None => return false,
            }
        }
    }

    pub async fn send_text(&mut self, text: String) {
        self.ws.send(Message::Text(text.into())).await.unwrap();
    }

    /// Sends a call of `M`; its number.
    pub async fn send<M: Method>(&mut self, params: &M::Params) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let frame = ClientFrame::call::<M>(id, params);
        self.send_text(serde_json::to_string(&frame).unwrap()).await;
        id
    }

    /// The answer to call `id`, keeping the events and other answers that
    /// come meanwhile (answers come in any order).
    pub async fn answer(&mut self, id: u64) -> Result<Value, ApiError> {
        loop {
            if let Some(a) = self.answers.remove(&id) {
                return a;
            }
            match self.frame().await {
                Some(ServerFrame::Result { id, result }) => {
                    self.answers.insert(id, Ok(result));
                }
                Some(ServerFrame::Error { id, error }) => {
                    self.answers.insert(id, Err(error));
                }
                Some(ServerFrame::Event(e)) => self.heard.push_back(e),
                Some(other) => panic!("waiting for answer {id}, got {other:?}"),
                None => panic!("the connection closed while answer {id} was due"),
            }
        }
    }

    /// `M` called over the WebSocket.
    pub async fn call<M: Method>(&mut self, params: M::Params) -> Result<M::Result, ApiError> {
        let id = self.send::<M>(&params).await;
        self.answer(id)
            .await
            .map(|v| serde_json::from_value(v).expect("the answer reads"))
    }
}
