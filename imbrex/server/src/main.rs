//! `imbrex-server` (this crate's binary, named for the product): the PDM's
//! API on Postgres.
//!
//! ```text
//! imbrex-server --database-url postgres://user@host/db [--listen 127.0.0.1:7341]
//!               [--setup-secret <secret>] [--behind-proxy] [--keep-events-days <n>]
//! imbrex-server compose [--managed-database]   compose.yaml, on standard output
//! imbrex-server init [--address <domain>] [--managed-database]   its .env, secrets made
//! imbrex-server setup [--org …] [--name …] [--email …]   the first admin
//! imbrex-server updater      what updates an install when an admin asks for it, a script
//! imbrex-server answers      whether the server beside it, in its container, answers
//! ```
//!
//! All but the first are an install's ([`cli`]).
//!
//! Each option also comes from the environment (`IMBREX_DATABASE_URL`,
//! `IMBREX_LISTEN`, `IMBREX_SETUP_SECRET`, `IMBREX_BEHIND_PROXY`,
//! `IMBREX_KEEP_EVENTS_DAYS`: the PDM's id in capitals, cad-brand). A
//! server on the internet takes a setup secret and runs behind Caddy;
//! 0 days keeps events for good. Migrates the database at start, refusing one a newer
//! server migrated; stops on Ctrl-C or SIGTERM, finishing the requests it
//! has. TLS is Caddy's, in front of it: on a network,
//! put it behind a proxy that has it.

mod cli;

use anyhow::{Context, bail};
use sqlx::postgres::PgPoolOptions;

const DEFAULT_LISTEN: &str = "127.0.0.1:7341";

struct Args {
    database_url: String,
    listen: String,
    opts: pdm_server::Options,
}

impl Args {
    fn parse() -> anyhow::Result<Args> {
        let var = |what: &str| format!("{}_{what}", cad_brand::PDM_ID.to_uppercase());
        let mut database_url = std::env::var(var("DATABASE_URL")).ok();
        let mut listen = std::env::var(var("LISTEN")).ok();
        let mut setup_secret = std::env::var(var("SETUP_SECRET"))
            .ok()
            .filter(|s| !s.trim().is_empty());
        let mut behind_proxy = std::env::var(var("BEHIND_PROXY"))
            .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"));
        let mut keep_days = std::env::var(var("KEEP_EVENTS_DAYS")).ok();
        let mut address = std::env::var(var("ADDRESS"))
            .ok()
            .filter(|s| !s.trim().is_empty());
        let source = std::env::var(var("SOURCE"))
            .ok()
            .filter(|s| !s.trim().is_empty());
        let mut args = std::env::args().skip(1);
        while let Some(a) = args.next() {
            match a.as_str() {
                "--database-url" => database_url = args.next(),
                "--listen" => listen = args.next(),
                "--setup-secret" => setup_secret = args.next().filter(|s| !s.trim().is_empty()),
                "--behind-proxy" => behind_proxy = true,
                "--keep-events-days" => keep_days = args.next(),
                "--address" => address = args.next(),
                "-h" | "--help" => {
                    let p = cad_brand::SERVER_PROGRAM;
                    println!(
                        "{}'s server\n\n{p} --database-url postgres://... [--listen {DEFAULT_LISTEN}]\n    [--setup-secret <secret>] [--behind-proxy] [--keep-events-days <n>]\n\nor {}, {}, {}, {} and {} in the environment, {} for a served store, and {} for where a changed server's source is\n\nAn install (docker compose):\n  {p} compose > compose.yaml\n  {p} init --address <domain> > .env\n  {p} setup     the organisation and its first admin, once",
                        cad_brand::PDM,
                        var("DATABASE_URL"),
                        var("LISTEN"),
                        var("SETUP_SECRET"),
                        var("BEHIND_PROXY"),
                        var("KEEP_EVENTS_DAYS"),
                        var("S3_*"),
                        var("SOURCE"),
                    );
                    std::process::exit(0);
                }
                other => bail!("unknown argument {other}. Use --help to see the arguments."),
            }
        }
        let s3 = s3_from_env(&var)?;
        let keep_events = match keep_days.as_deref().map(str::trim) {
            None | Some("") => Some(pdm_server::KEEP_EVENTS),
            Some(n) => match n.parse::<u64>() {
                Ok(0) => None,
                Ok(days) => Some(std::time::Duration::from_secs(days * 86_400)),
                Err(_) => bail!("--keep-events-days must be a number of days, not {n}"),
            },
        };
        Ok(Args {
            database_url: database_url.with_context(|| {
                format!(
                    "no database was given. Use --database-url or {}.",
                    var("DATABASE_URL")
                )
            })?,
            listen: listen.unwrap_or_else(|| DEFAULT_LISTEN.to_string()),
            opts: pdm_server::Options {
                setup_secret,
                behind_proxy,
                keep_events,
                s3,
                address,
                source,
                updater: std::env::var_os(var("UPDATER"))
                    .filter(|d| !d.is_empty())
                    .map(Into::into),
            },
        })
    }
}

/// The served store from `IMBREX_S3_ENDPOINT`, `_BUCKET`, `_REGION`,
/// `_KEY_ID`, `_SECRET`, and `_PUBLIC_ENDPOINT` and `_PATH_STYLE` where
/// they differ from the endpoint's and `true`; none
/// without an endpoint: the store is a folder.
fn s3_from_env(var: &dyn Fn(&str) -> String) -> anyhow::Result<Option<pdm_server::s3::S3Config>> {
    use pdm_server::s3::{Endpoint, S3Config};
    let get = |k: &str| {
        std::env::var(var(k))
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let Some(endpoint) = get("S3_ENDPOINT") else {
        return Ok(None);
    };
    let need = |k: &str| {
        get(k).with_context(|| format!("{} is needed with {}", var(k), var("S3_ENDPOINT")))
    };
    let endpoint = Endpoint::parse(&endpoint).with_context(|| {
        format!(
            "{} must be https://host or http://host:port",
            var("S3_ENDPOINT")
        )
    })?;
    let public = match get("S3_PUBLIC_ENDPOINT") {
        Some(p) => Some(Endpoint::parse(&p).with_context(|| {
            format!(
                "{} must be https://host or http://host:port",
                var("S3_PUBLIC_ENDPOINT")
            )
        })?),
        None => None,
    };
    Ok(Some(S3Config {
        endpoint,
        public,
        bucket: need("S3_BUCKET")?,
        region: get("S3_REGION").unwrap_or_else(|| "us-east-1".into()),
        key_id: need("S3_KEY_ID")?,
        secret: need("S3_SECRET")?,
        path_style: !get("S3_PATH_STYLE")
            .is_some_and(|v| matches!(v.as_str(), "0" | "false" | "no")),
    }))
}

/// The store on this machine (Garage in the compose, `IMBREX_STORE_ADMIN`
/// and `_STORE_ADMIN_TOKEN`), made ready before the server serves.
async fn store_ready(opts: &pdm_server::Options) -> anyhow::Result<()> {
    let var = |k: &str| format!("{}_{k}", cad_brand::PDM_ID.to_uppercase());
    let get = |k: &str| {
        std::env::var(var(k))
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let Some(admin) = get("STORE_ADMIN") else {
        return Ok(());
    };
    let token = get("STORE_ADMIN_TOKEN").with_context(|| {
        format!(
            "{} is needed with {}",
            var("STORE_ADMIN_TOKEN"),
            var("STORE_ADMIN")
        )
    })?;
    let s3 = opts
        .s3
        .as_ref()
        .with_context(|| format!("{} needs the store's {}", var("STORE_ADMIN"), var("S3_*")))?;
    pdm_server::garage::ready(&pdm_server::garage::Ready {
        admin: &admin,
        token: &token,
        bucket: &s3.bucket,
        key_id: &s3.key_id,
        secret: &s3.secret,
    })
    .await
    .context("making the store on this machine ready")?;
    log::info!("the store on this machine is ready: bucket {}", s3.bucket);
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,sqlx::postgres::notice=warn"),
    )
    .init();
    let mut given = std::env::args().skip(1);
    match std::env::args().nth(1).as_deref() {
        Some("compose") => return cli::compose_cmd(given.by_ref().skip(1)),
        Some("init") => return cli::init(given.by_ref().skip(1)),
        Some("setup") => return cli::setup(given.by_ref().skip(1)).await,
        Some("updater") => {
            print!("{}", pdm_server::updates::script());
            return Ok(());
        }
        Some("answers") => return cli::answers().await,
        _ => {}
    }
    let args = Args::parse()?;
    if args.opts.behind_proxy && args.opts.s3.is_none() {
        log::warn!(
            "no served store ({}_S3_ENDPOINT unset): every computer must reach the store's folder itself",
            cad_brand::PDM_ID.to_uppercase()
        );
    }
    store_ready(&args.opts).await?;
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .connect(&args.database_url)
        .await
        .context("connecting to Postgres")?;
    pdm_server::migrate(&pool).await?;
    let listener = tokio::net::TcpListener::bind(&args.listen)
        .await
        .with_context(|| format!("listening on {}", args.listen))?;
    log::info!(
        "{}'s server {} on {}",
        cad_brand::PDM,
        pdm_server::VERSION,
        args.listen
    );
    let app = pdm_server::app_with(pool, args.opts)
        .await
        .context("listening for events")?;
    // each request knows the address it came from, for the throttle
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(stopped())
    .await?;
    log::info!("{}'s server stopped", cad_brand::PDM);
    Ok(())
}

/// Ctrl-C, or SIGTERM where there is one (a service manager stopping it).
async fn stopped() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = term => {}
    }
}
