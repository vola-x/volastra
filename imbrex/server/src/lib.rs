//! # pdm-server
//!
//! The PDM's server: items,
//! their branches and versions, locks, bookmarks, users, projects and the
//! computers they sign in on, kept in Postgres and served as JSON under `/v1`. It
//! never reads a file: the store is the clients', and what the server
//! knows of a file is its hash, its size and the manifest the app sends.
//! It knows no FreeCAD.
//!
//! Strictness lives in the database as well as here: versions, what they
//! reference and the audit log are write-once (triggers refuse to change
//! them, `migrations/0001_initial.sql`), a lock is a row its branch's key
//! makes single, and a commit is one transaction.
//!
//! - [`error`]: failures as the API answers them.
//! - [`db`]: the schema, migrated at start, and the conversions queries need.
//! - [`auth`]: passwords, device tokens, the [`auth::Caller`], roles.
//! - [`ops`]: the methods' bodies; [`dispatch`]: a method called by name.
//! - [`events`]: written with each change, told to the connections.
//! - [`updates`]: an Admin's ask to update this server, and how it goes.
//! - `ws`: the app's connection (`GET /v1/ws`); `http`: before a token, and
//!   `POST /v1/call/<method>` for scripts and tests.

pub mod auth;
pub mod db;
pub mod dispatch;
pub mod error;
pub mod events;
pub mod garage;
mod http;
pub mod ops;
pub mod s3;
pub mod throttle;
pub mod updates;
mod ws;

/// Imbrex's version: this crate's own, apart from the app's.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
// The app sets up and updates to the published image of this version. Raise
// `cad_brand::SERVER_VERSION` with it.
const _: () = {
    let (ours, asked) = (VERSION.as_bytes(), cad_brand::SERVER_VERSION.as_bytes());
    assert!(
        ours.len() == asked.len(),
        "cad_brand::SERVER_VERSION is another version"
    );
    let mut i = 0;
    while i < ours.len() {
        assert!(
            ours[i] == asked[i],
            "cad_brand::SERVER_VERSION is another version"
        );
        i += 1;
    }
};

pub use db::{MigrateError, migrate};
pub use http::first_admin;

use axum::Router;
use axum::routing::{get, post};
use sqlx::PgPool;
use std::sync::Arc;

/// What every handler shares.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub hub: Arc<events::Hub>,
    pub opts: Arc<Options>,
    pub throttle: Arc<throttle::Throttle>,
    /// The bucket, when the store is served; none:
    /// a folder the computers reach themselves.
    pub store: Option<s3::S3>,
    pub updates: Arc<updates::Updates>,
}

/// How a server is run, beyond its database: what a server on the internet
/// needs and one on this computer does not.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// `/v1/setup` takes this secret, where there is one
    /// (`IMBREX_SETUP_SECRET`): a fresh server on the internet cannot be
    /// claimed by whoever finds it first.
    pub setup_secret: Option<String>,
    /// Behind a proxy on this machine or a private network (Caddy, in the
    /// compose): the address it forwards for is the caller's, for the
    /// throttle.
    pub behind_proxy: bool,
    /// Events older than this are pruned, hourly; none: kept for good.
    pub keep_events: Option<std::time::Duration>,
    /// The store as an S3 bucket the server holds the key of (`IMBREX_S3_*`);
    /// none: a folder.
    pub s3: Option<s3::S3Config>,
    /// Where people reach the server (`IMBREX_ADDRESS`): a domain, or a
    /// whole URL; what an invitation's link names.
    pub address: Option<String>,
    /// Where this server's source is (`IMBREX_SOURCE`), a URL, for one that
    /// has been changed; none: where Imbrex's is published. The AGPL has
    /// whoever runs a changed server offer its source to those who use it.
    pub source: Option<String>,
    /// The folder shared with the updater (`IMBREX_UPDATER`), where there is
    /// one: an Admin can then update this server from the app.
    pub updater: Option<std::path::PathBuf>,
}

impl Options {
    /// Where the source of this server is, for the pages it serves.
    pub fn source_url(&self) -> &str {
        self.source
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .unwrap_or(cad_brand::SOURCE)
    }

    /// The address people reach the server at, as a URL with no `/` at
    /// its end: `https://` before a bare domain.
    pub fn base_url(&self) -> Option<String> {
        let a = self.address.as_deref()?.trim().trim_end_matches('/');
        if a.is_empty() {
            None
        } else if a.contains("://") {
            Some(a.to_owned())
        } else {
            Some(format!("https://{a}"))
        }
    }
}

/// Whether this server serves its store: what `hello` and every `Org` say.
static SERVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this server serves its store ([`Options::s3`]).
pub fn served() -> bool {
    SERVED.load(std::sync::atomic::Ordering::Relaxed)
}

/// How long events are kept by default: half a year, far past any
/// computer's time away.
pub const KEEP_EVENTS: std::time::Duration = std::time::Duration::from_secs(183 * 86_400);

/// The whole API on `pool`, which [`migrate`] has brought up to date, its
/// events heard from now on, run as on one computer.
pub async fn app(pool: PgPool) -> Result<Router, sqlx::Error> {
    app_with(
        pool,
        Options {
            keep_events: Some(KEEP_EVENTS),
            ..Options::default()
        },
    )
    .await
}

/// [`app`], run as `opts` say.
pub async fn app_with(pool: PgPool, opts: Options) -> Result<Router, sqlx::Error> {
    // read now: the program's file may be gone by the first hello
    let _ = build();
    let hub = events::Hub::start(pool.clone()).await?;
    if let Some(keep) = opts.keep_events {
        events::prune_every_hour(pool.clone(), keep);
    }
    let store = opts.s3.clone().map(s3::S3::new);
    SERVED.store(store.is_some(), std::sync::atomic::Ordering::Relaxed);
    if let Some(bucket) = &store {
        ops::store::sweep_every_hour(pool.clone(), bucket.clone());
    }
    let updates = Arc::new(updates::Updates::new(opts.updater.clone()));
    updates.clone().watch();
    Ok(router(AppState {
        pool,
        updates,
        hub,
        opts: Arc::new(opts),
        throttle: Arc::new(throttle::Throttle::default()),
        store,
    }))
}

/// This server's build, as `hello` says it: when its program was built
/// (its file's time, read once as it starts) and the schema it migrates
/// to. The app restarts a computer's own server from a newer app by
/// these.
pub fn build() -> Option<pdm_protocol::ServerBuild> {
    static BUILD: std::sync::OnceLock<Option<pdm_protocol::ServerBuild>> =
        std::sync::OnceLock::new();
    *BUILD.get_or_init(|| {
        Some(pdm_protocol::ServerBuild {
            built_ms: program_built_ms()?,
            schema: db::SCHEMA,
        })
    })
}

/// When the running program's file was last written (built), in
/// milliseconds since the Unix epoch; the app weighs its own the same
/// way.
pub fn program_built_ms() -> Option<u64> {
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

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/hello", get(http::hello))
        .route("/v1/setup", post(http::setup))
        .route("/v1/sessions", post(http::sign_in))
        .route("/v1/join", post(http::join))
        .route("/v1/join/peek", post(http::join_peek))
        .route("/join", get(http::join_page))
        .route(pdm_protocol::UPDATING, get(updates::updating))
        .route("/v1/call/{method}", post(http::call))
        .route("/v1/ws", get(ws::upgrade))
        .fallback(http::no_such_request)
        .with_state(state)
}
