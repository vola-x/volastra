//! A throwaway Postgres for the PDM's tests, and the server live on it.
//!
//! One cluster per test binary, made with the `initdb` and `postgres` found
//! on this computer (`PDM_PG_BIN`, the `PATH`, Postgres.app, Homebrew,
//! Debian's folders) in the target folder, fsync off, on a free local port.
//! It is started under a shell that stops it when its stdin closes, which
//! happens when the test binary exits however it ends. Each test gets its own
//! database, copied from a migrated template.
//!
//! `PDM_TEST_DATABASE_URL` (a database URL whose user may create
//! databases) uses a running server instead. With neither, [`database`]
//! answers none and the test says it was skipped.

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection, PgPool};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const TEMPLATE: &str = "pdm_template";

struct Pg {
    /// The `postgres` database, for making the tests' own.
    admin: PgConnectOptions,
}

static PG: OnceLock<Option<Pg>> = OnceLock::new();
/// The cluster's shell; never dropped, so its stdin closes only when the
/// test binary exits.
static SERVER: Mutex<Option<Child>> = Mutex::new(None);

fn pg(tmp: &Path) -> Option<&'static Pg> {
    PG.get_or_init(|| {
        let tmp = tmp.to_path_buf();
        // its own thread: the template is migrated on a runtime of its own,
        // and the caller is inside a test's
        std::thread::spawn(move || start(&tmp))
            .join()
            .unwrap_or_else(|_| panic!("starting the tests' Postgres panicked"))
    })
    .as_ref()
}

fn start(tmp: &Path) -> Option<Pg> {
    let admin = match std::env::var("PDM_TEST_DATABASE_URL") {
        Ok(url) => PgConnectOptions::from_str(&url).expect("PDM_TEST_DATABASE_URL reads"),
        Err(_) => start_cluster(tmp)?,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(make_template(&admin));
    Some(Pg { admin })
}

fn find_bin() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::var("PDM_PG_BIN") {
        dirs.push(d.into());
    }
    if let Ok(path) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.push("/Applications/Postgres.app/Contents/Versions/latest/bin".into());
    for v in ["18", "17", "16", "15"] {
        dirs.push(format!("/opt/homebrew/opt/postgresql@{v}/bin").into());
        dirs.push(format!("/usr/local/opt/postgresql@{v}/bin").into());
        dirs.push(format!("/usr/lib/postgresql/{v}/bin").into());
    }
    dirs.into_iter()
        .find(|d| d.join("initdb").is_file() && d.join("postgres").is_file())
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("a free local port")
}

fn start_cluster(tmp: &Path) -> Option<PgConnectOptions> {
    let Some(bin) = find_bin() else {
        eprintln!("The PDM's tests: no Postgres found (PDM_PG_BIN, PATH, Postgres.app, Homebrew)");
        return None;
    };
    let root = tmp.to_path_buf();
    std::fs::create_dir_all(&root).expect("the tests' folder");
    remove_stopped_clusters(&root);
    let dir = root.join(format!("pdm-pg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = Command::new(bin.join("initdb"))
        .arg("-D")
        .arg(&dir)
        .args(["-U", "postgres", "--auth=trust", "-E", "UTF8", "--no-sync"])
        .output()
        .expect("initdb runs");
    assert!(
        out.status.success(),
        "initdb failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let port = free_port();
    let log = std::fs::File::create(dir.join("server.log")).expect("a log file");
    let child = Command::new("sh")
        .arg("-c")
        .arg(r#""$0" "$@" & pid=$!; read _; kill "$pid"; wait "$pid""#)
        .arg(bin.join("postgres"))
        .arg("-D")
        .arg(&dir)
        .args(["-p", &port.to_string()])
        .args([
            "-c",
            "listen_addresses=127.0.0.1",
            "-c",
            "unix_socket_directories=",
            "-c",
            "max_connections=300",
            "-F",
        ])
        .stdin(Stdio::piped())
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .expect("postgres starts");
    *SERVER.lock().unwrap() = Some(child);
    Some(
        PgConnectOptions::new()
            .host("127.0.0.1")
            .port(port)
            .username("postgres")
            .database("postgres")
            .disable_statement_logging(),
    )
}

/// Earlier runs' clusters whose server is gone.
fn remove_stopped_clusters(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with("pdm-pg-") && !p.join("postmaster.pid").exists() {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

async fn connect_admin(admin: &PgConnectOptions) -> sqlx::PgConnection {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match admin.connect().await {
            Ok(c) => return c,
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => panic!("the tests' Postgres did not answer: {e}"),
        }
    }
}

async fn make_template(admin: &PgConnectOptions) {
    let mut c = connect_admin(admin).await;
    sqlx::raw_sql(&format!("drop database if exists {TEMPLATE}"))
        .execute(&mut c)
        .await
        .expect("dropping an old template");
    sqlx::raw_sql(&format!("create database {TEMPLATE}"))
        .execute(&mut c)
        .await
        .expect("making the template");
    c.close().await.ok();
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(admin.clone().database(TEMPLATE))
        .await
        .expect("connecting to the template");
    pdm_server::migrate(&pool)
        .await
        .expect("migrating the template");
    // migrating twice changes nothing
    pdm_server::migrate(&pool)
        .await
        .expect("migrating the template again");
    pool.close().await;
}

/// A fresh, migrated database of its own, or none without Postgres. `tmp`
/// is where the cluster goes, the first time: the test's
/// `env!("CARGO_TARGET_TMPDIR")`.
pub async fn database(tmp: &Path) -> Option<PgPool> {
    let pg = pg(tmp)?;
    let name = format!("t_{}", uuid::Uuid::now_v7().simple());
    let mut c = connect_admin(&pg.admin).await;
    // two copies of the template at once can collide: try again
    let mut tries = 0;
    loop {
        match sqlx::raw_sql(&format!("create database {name} template {TEMPLATE}"))
            .execute(&mut c)
            .await
        {
            Ok(_) => break,
            Err(e) if tries < 50 && e.to_string().contains("being accessed by other users") => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => panic!("making a test database: {e}"),
        }
    }
    c.close().await.ok();
    Some(
        PgPoolOptions::new()
            .max_connections(8)
            .connect_with(pg.admin.clone().database(&name))
            .await
            .expect("connecting to a test database"),
    )
}

/// The server on `pool`, live on a free local port: its address.
pub async fn serve(pool: PgPool) -> SocketAddr {
    let router = pdm_server::app(pool)
        .await
        .expect("the server starts on its database");
    serve_router(router).await
}

/// The server on `pool` on `port` when it is free, else on any: the
/// harness's servers keep one port, so a picture showing their address
/// stays the same from run to run.
pub async fn serve_on(pool: PgPool, port: u16) -> SocketAddr {
    let router = pdm_server::app(pool)
        .await
        .expect("the server starts on its database");
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
    };
    listen(listener, router)
}

/// `router` live on a free local port: its address.
pub async fn serve_router(router: axum::Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    listen(listener, router)
}

fn listen(listener: tokio::net::TcpListener, router: axum::Router) -> SocketAddr {
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    addr
}
