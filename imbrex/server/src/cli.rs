//! What an admin runs beside serving: `compose` and
//! `init` print the two files an install is, and `setup` makes its
//! organisation and first admin on the server's own machine.
//!
//! The files are written from here, not kept in the repository, so the
//! products' names in them are `cad-brand`'s and an image always
//! prints the compose it was made for.

use anyhow::{Context, bail};
use cad_brand::{APP, PDM, PDM_ID, SERVER_PROGRAM};
use pdm_protocol::UPDATING;
use std::io::{BufRead, Write};

/// The image this binary was built into (`make server-image`): what `init`
/// writes for the compose to run. None for a binary cargo built here.
const IMAGE: Option<&str> = option_env!("PDM_IMAGE");

/// The port the server listens on inside the compose, reached by Caddy
/// alone.
pub const PORT: u16 = 7341;

/// A setting's name in the environment: the PDM's id in capitals.
fn var(k: &str) -> String {
    format!("{}_{k}", PDM_ID.to_uppercase())
}

/// What an install is made of beside the server and Caddy.
#[derive(Clone, Copy, Debug, Default)]
pub struct Install {
    /// The database is one run elsewhere (DigitalOcean's Managed Postgres):
    /// no Postgres here, the server reaching the one `.env` names, over TLS.
    pub managed_database: bool,
    /// The files on this machine's own disk, in Garage, an S3 server in the
    /// compose (one Droplet), reached by computers
    /// through Caddy at the address's `/s3`; else a bucket elsewhere
    /// (Spaces), which `.env` names.
    pub local_store: bool,
    /// The updater is on the machine (`updater`): the two folders shared with
    /// it, and its progress served by Caddy while the server is away.
    pub updater: bool,
}

/// Garage's image, pinned: a new one is tried before it goes in.
pub const GARAGE_IMAGE: &str = "dxflrs/garage:v2.2.0";
/// The local store's bucket, made by the server as it starts.
const LOCAL_BUCKET: &str = "store";
/// The path Caddy hands to the local store, stripped as it does.
const LOCAL_PREFIX: &str = "/s3";

/// `compose.yaml`: Caddy in front, the server, and Postgres, on the
/// compose's own network. Only Caddy listens outside; Postgres and the
/// server have no port on the machine. See [`Install`] for the choices.
pub fn compose(install: Install) -> String {
    let Install {
        managed_database: managed,
        local_store: local,
        updater,
    } = install;
    let id = PDM_ID;
    let v = |k: &str| var(k);
    let need = |k: &str| format!("${{{}:?set {} in .env}}", v(k), v(k));
    let opt = |k: &str| format!("${{{}:-}}", v(k));
    let mut depends = Vec::new();
    if !managed {
        depends.push("      postgres:\n        condition: service_healthy\n".to_owned());
    }
    if local {
        depends.push("      store:\n        condition: service_started\n".to_owned());
    }
    let depends = if depends.is_empty() {
        String::new()
    } else {
        format!("    depends_on:\n{}", depends.concat())
    };
    let store_env = if local {
        format!(
            "      {s3_endpoint}: http://store:3900\n      \
             {s3_public}: {address}{LOCAL_PREFIX}\n      \
             {s3_bucket}: {LOCAL_BUCKET}\n      \
             {s3_region}: garage\n      \
             {s3_key}: {s3_key_v}\n      \
             {s3_secret}: {s3_secret_v}\n      \
             {s3_path}: \"1\"\n      \
             {admin}: http://store:3903\n      \
             {admin_token}: {admin_token_v}\n",
            address = need("ADDRESS"),
            s3_endpoint = v("S3_ENDPOINT"),
            s3_public = v("S3_PUBLIC_ENDPOINT"),
            s3_bucket = v("S3_BUCKET"),
            s3_region = v("S3_REGION"),
            s3_key = v("S3_KEY_ID"),
            s3_key_v = need("S3_KEY_ID"),
            s3_secret = v("S3_SECRET"),
            s3_secret_v = need("S3_SECRET"),
            s3_path = v("S3_PATH_STYLE"),
            admin = v("STORE_ADMIN"),
            admin_token = v("STORE_ADMIN_TOKEN"),
            admin_token_v = need("STORE_ADMIN_TOKEN"),
        )
    } else {
        format!(
            "      {}: {}\n      {}: {}\n      {}: {}\n      {}: {}\n      {}: {}\n      {}: {}\n      {}: {}\n",
            v("S3_ENDPOINT"),
            need("S3_ENDPOINT"),
            v("S3_PUBLIC_ENDPOINT"),
            opt("S3_PUBLIC_ENDPOINT"),
            v("S3_BUCKET"),
            need("S3_BUCKET"),
            v("S3_REGION"),
            opt("S3_REGION"),
            v("S3_KEY_ID"),
            need("S3_KEY_ID"),
            v("S3_SECRET"),
            need("S3_SECRET"),
            v("S3_PATH_STYLE"),
            opt("S3_PATH_STYLE"),
        )
    };
    // the store's route first: Caddy strips /s3 and passes the rest, Host
    // and all, so the signature the server made holds
    let store_route = if local {
        format!(
            "        handle_path {LOCAL_PREFIX}/* {{\n          reverse_proxy store:3900\n        }}\n"
        )
    } else {
        String::new()
    };
    // the container may write in one folder and only read the other
    let (updater_env, updater_volumes) = if updater {
        (
            format!("      {}: /update\n", v("UPDATER")),
            "    volumes:\n      - ./update/asked:/update/asked\n      - ./update/said:/update/said:ro\n",
        )
    } else {
        (String::new(), "")
    };
    let (said_volume, said_route) = if updater {
        (
            "      - ./update/said:/srv/update:ro\n",
            format!(
                "        handle {UPDATING} {{\n          root * /srv/update\n          rewrite * /state.json\n          header Cache-Control no-store\n          file_server\n        }}\n"
            ),
        )
    } else {
        ("", String::new())
    };
    let postgres = if managed {
        String::new()
    } else {
        format!(
            r#"
  postgres:
    image: postgres:17-alpine
    restart: unless-stopped
    environment:
      POSTGRES_USER: {id}
      POSTGRES_DB: {id}
      # used only as the volume is first made: changing it later changes nothing
      POSTGRES_PASSWORD: {password}
    volumes:
      - postgres:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U {id} -d {id}"]
      interval: 5s
      timeout: 5s
      retries: 30
"#,
            password = need("DATABASE_PASSWORD"),
        )
    };
    let store = if local {
        format!(
            r#"
  # the files, on this machine's disk: Garage, an S3 server, made ready by
  # the server as it starts (its layout, the server's key, the bucket)
  store:
    image: {GARAGE_IMAGE}
    restart: unless-stopped
    environment:
      GARAGE_RPC_SECRET: {rpc}
      GARAGE_ADMIN_TOKEN: {token}
    configs:
      - source: garage
        target: /etc/garage.toml
    volumes:
      - store-meta:/var/lib/garage/meta
      - store-data:/var/lib/garage/data
"#,
            rpc = need("STORE_RPC_SECRET"),
            token = need("STORE_ADMIN_TOKEN"),
        )
    } else {
        String::new()
    };
    let garage_config = if local {
        r#"  garage:
    content: |
      metadata_dir = "/var/lib/garage/meta"
      data_dir = "/var/lib/garage/data"
      db_engine = "sqlite"
      replication_factor = 1
      rpc_bind_addr = "[::]:3901"
      rpc_public_addr = "127.0.0.1:3901"
      [s3_api]
      s3_region = "garage"
      api_bind_addr = "[::]:3900"
      [admin]
      api_bind_addr = "[::]:3903"
"#
    } else {
        ""
    };
    let mut volumes = String::from("  caddy-data:\n  caddy-config:\n");
    if !managed {
        volumes.push_str("  postgres:\n");
    }
    if local {
        volumes.push_str("  store-meta:\n  store-data:\n");
    }
    format!(
        r#"# {PDM}'s server, its database, and Caddy in front of it for TLS. Its settings are in .env beside it: `{SERVER_PROGRAM} init` made it.
#
#   docker compose up -d                       start, and after a change to .env
#   docker compose exec server {SERVER_PROGRAM} setup   the organisation and its first admin, once
#   docker compose logs -f server              what it says
#   docker compose pull && docker compose up -d    update: the server migrates
#                                              its database as it starts
name: {id}
services:
  caddy:
    image: caddy:2
    restart: unless-stopped
    # the certificate for the address, got and renewed by Caddy; requests
    # and the WebSocket passed to the server (the Caddyfile, below)
    ports:
      - "80:80"
      - "443:443"
      - "443:443/udp"
    configs:
      - source: caddyfile
        target: /etc/caddy/Caddyfile
    volumes:
      - caddy-data:/data
      - caddy-config:/config
{said_volume}    depends_on:
      - server

  server:
    image: {image}
    restart: unless-stopped
    environment:
      {db_url}: {db_url_v}
      {listen}: 0.0.0.0:{PORT}
      {behind}: "1"
      {addr}: {address}
      {secret}: {secret_v}
      {source}: {source_v}
{store_env}{updater_env}{updater_volumes}{depends}{postgres}{store}
configs:
  caddyfile:
    content: |
      {address} {{
{store_route}{said_route}        handle {{
          reverse_proxy server:{PORT}
        }}
      }}
{garage_config}
volumes:
{volumes}"#,
        address = need("ADDRESS"),
        image = need("IMAGE"),
        db_url = v("DATABASE_URL"),
        db_url_v = if managed {
            need("DATABASE_URL")
        } else {
            format!(
                "postgres://{id}:{}@postgres:5432/{id}",
                need("DATABASE_PASSWORD")
            )
        },
        listen = v("LISTEN"),
        behind = v("BEHIND_PROXY"),
        addr = v("ADDRESS"),
        secret = v("SETUP_SECRET"),
        secret_v = opt("SETUP_SECRET"),
        source = v("SOURCE"),
        source_v = opt("SOURCE"),
    )
}

/// `n` random bytes as hex: a secret that pastes into a URL and a shell
/// as it is.
fn random_hex(n: usize) -> anyhow::Result<String> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// `.env`: an install's settings, its database password and setup secret
/// made here, the address given or to fill in, the bucket's to fill in.
/// With a managed database, its connection string to fill in where the
/// password of the compose's own would be; with the local store, its keys
/// made here where the bucket's would be filled in.
pub fn env(address: Option<&str>, install: Install) -> anyhow::Result<String> {
    let managed = install.managed_database;
    let v = |k: &str| var(k);
    let image = IMAGE.unwrap_or_default();
    let image_note = if image.is_empty() {
        "\n# This binary was not built into an image: name the one to run.".to_owned()
    } else {
        String::new()
    };
    Ok(format!(
        r#"# {PDM}'s server: an install's settings, read by compose.yaml beside
# this file. Keep it private: it holds the database's password and the
# store's key. Made by `{SERVER_PROGRAM} init`.

# Where people reach the server: a domain whose DNS record points at this
# machine (Caddy gets its certificate). For a try on this computer:
# http://localhost
{addr}={address}

# The server's image.{image_note}
{img}={image}

{database}
# Made for this install: read only by setting up from {APP}
# (`docker compose exec server {SERVER_PROGRAM} setup` needs none).
{secret}={secret_v}

{store}"#,
        addr = v("ADDRESS"),
        address = address
            .map(|a| a.trim().to_owned())
            .unwrap_or_else(|| format!("{PDM_ID}.example.com")),
        img = v("IMAGE"),
        database = if managed {
            format!(
                "# The managed database's connection string, as its provider shows it, with\n\
                 # ?sslmode=require (DigitalOcean's has it): the server reaches it over TLS.\n{}=",
                v("DATABASE_URL")
            )
        } else {
            format!(
                "# Made for this install: read only as the database's volume is first made.\n{}={}",
                v("DATABASE_PASSWORD"),
                random_hex(16)?
            )
        },
        secret = v("SETUP_SECRET"),
        secret_v = random_hex(16)?,
        store = if install.local_store {
            format!(
                "# The store: the files on this machine's disk, in Garage (the compose's\n\
                 # store). Its key, made for this install, which only the server holds.\n\
                 {}=GK{}\n{}={}\n\
                 # Garage's own: how its parts speak, and its admin API's token, which\n\
                 # the server uses to make it ready as it starts.\n{}={}\n{}={}\n",
                v("S3_KEY_ID"),
                random_hex(12)?,
                v("S3_SECRET"),
                random_hex(32)?,
                v("STORE_RPC_SECRET"),
                random_hex(32)?,
                v("STORE_ADMIN_TOKEN"),
                random_hex(32)?,
            )
        } else {
            format!(
                "# The store: a private S3 bucket and a key for it alone, which only the\n\
                 # server holds. On DigitalOcean Spaces the endpoint is\n\
                 # https://<region>.digitaloceanspaces.com and the region its code (fra1,\n\
                 # ams3, nyc3, sfo3, sgp1, syd1 …).\n\
                 {}=\n{}=\n{}=\n{}=\n{}=\n\
                 # Only where computers reach the bucket by another address than the\n\
                 # server does (a local S3 server on another machine's network).\n{}=\n\
                 # 0 for a store that takes only bucket.host addresses.\n{}=1\n",
                v("S3_ENDPOINT"),
                v("S3_REGION"),
                v("S3_BUCKET"),
                v("S3_KEY_ID"),
                v("S3_SECRET"),
                v("S3_PUBLIC_ENDPOINT"),
                v("S3_PATH_STYLE"),
            )
        },
    ))
}

/// `--managed-database`, `--local-store` and `--updater`, read from `a`;
/// false when `a` is none of them.
fn install_flag(install: &mut Install, a: &str) -> bool {
    match a {
        "--managed-database" => install.managed_database = true,
        "--local-store" => install.local_store = true,
        "--updater" => install.updater = true,
        _ => return false,
    }
    true
}

/// `init [--address <domain>] [--managed-database] [--local-store]`: the
/// `.env` on standard output.
pub fn init(mut args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let (mut address, mut install) = (None, Install::default());
    while let Some(a) = args.next() {
        match a.as_str() {
            "--address" => address = args.next(),
            other if install_flag(&mut install, other) => {}
            other => bail!(
                "unknown argument {other}. init accepts --address <domain>, --managed-database and --local-store."
            ),
        }
    }
    let text = env(address.as_deref(), install)?;
    print!("{text}");
    // the setup code on the terminal, `.env` going to its file: Set Up on
    // Your Own Server asks for it
    let key = format!("{}=", var("SETUP_SECRET"));
    if let Some(code) = text.lines().find_map(|l| l.strip_prefix(key.as_str())) {
        eprintln!("Setup code: {code}");
    }
    Ok(())
}

/// `compose [--managed-database] [--local-store] [--updater]`: `compose.yaml` on
/// standard output.
pub fn compose_cmd(args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let mut install = Install::default();
    for a in args {
        if !install_flag(&mut install, &a) {
            bail!(
                "unknown argument {a}. compose accepts --managed-database, --local-store and --updater."
            );
        }
    }
    print!("{}", compose(install));
    Ok(())
}

/// `answers`: run in the server's container, whether the server there
/// answers. The updater asks it, since nothing but the proxy reaches the
/// server from outside.
pub async fn answers() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let asked = async {
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", PORT)).await?;
        c.write_all(b"GET /v1/hello HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut said = String::new();
        c.take(64 * 1024).read_to_string(&mut said).await?;
        anyhow::Ok(said)
    };
    let said = tokio::time::timeout(std::time::Duration::from_secs(5), asked)
        .await
        .context("the server took too long to answer")??;
    if !said.starts_with("HTTP/1.1 200") {
        bail!("the server answered with an error");
    }
    println!("{PDM} {} answers", pdm_server::VERSION);
    Ok(())
}

/// A line typed after `prompt`, or given already.
fn ask(prompt: &str, given: Option<String>) -> anyhow::Result<String> {
    if let Some(g) = given.filter(|g| !g.trim().is_empty()) {
        return Ok(g);
    }
    print!("{prompt}: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let line = line.trim().to_owned();
    if line.is_empty() {
        bail!("{prompt} is needed");
    }
    Ok(line)
}

/// A line typed after `prompt`, not shown as it is typed on a terminal.
fn ask_quietly(prompt: &str) -> anyhow::Result<String> {
    print!("{prompt}: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    without_echo(|| std::io::stdin().lock().read_line(&mut line))?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// `f` with the terminal's echo off, where standard input is one.
#[cfg(unix)]
fn without_echo<T>(f: impl FnOnce() -> T) -> T {
    use std::os::fd::AsRawFd;
    let fd = std::io::stdin().as_raw_fd();
    let mut was = std::mem::MaybeUninit::<libc::termios>::uninit();
    // SAFETY: tcgetattr fills `was` for a terminal and fails for anything
    // else, which leaves it unread
    if unsafe { libc::tcgetattr(fd, was.as_mut_ptr()) } != 0 {
        return f();
    }
    // SAFETY: filled by the tcgetattr that succeeded above
    let was = unsafe { was.assume_init() };
    let mut quiet = was;
    quiet.c_lflag &= !libc::ECHO;
    // SAFETY: a termios read from this very terminal, one flag changed
    unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) };
    let out = f();
    // SAFETY: as it was
    unsafe { libc::tcsetattr(fd, libc::TCSANOW, &was) };
    println!();
    out
}

#[cfg(not(unix))]
fn without_echo<T>(f: impl FnOnce() -> T) -> T {
    f()
}

/// `setup [--org <name>] [--name <name>] [--email <email>]`: the
/// organisation and its first admin, asked for what is not given, the
/// password always asked, twice, never an argument. Signs no computer in:
/// the admin signs in from the app.
pub async fn setup(mut args: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let (mut org, mut name, mut email, mut database_url) = (None, None, None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--org" => org = args.next(),
            "--name" => name = args.next(),
            "--email" => email = args.next(),
            "--database-url" => database_url = args.next(),
            other => bail!(
                "unknown argument {other}. setup accepts --org, --name and --email, and asks for the password."
            ),
        }
    }
    let database_url = database_url
        .or_else(|| std::env::var(var("DATABASE_URL")).ok())
        .with_context(|| {
            format!(
                "no database was given. Use --database-url or {}.",
                var("DATABASE_URL")
            )
        })?;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .context("connecting to Postgres")?;
    pdm_server::migrate(&pool).await?;
    let set_up: bool = sqlx::query_scalar("select exists (select 1 from users)")
        .fetch_one(&pool)
        .await?;
    if set_up {
        bail!("This server has already been set up. Sign in from {APP}.");
    }
    let org = ask("Organisation", org)?;
    let name = ask("Your name", name)?;
    let email = ask("Your email", email)?;
    let password = ask_quietly("Choose a password")?;
    if ask_quietly("Type the password again")? != password {
        bail!("The two passwords are different. Nothing was created.");
    }
    let (_, org) = pdm_server::first_admin(
        &pool,
        pdm_protocol::Setup {
            org_name: org,
            email: email.clone(),
            name,
            password,
            device_name: String::new(),
            store_location: String::new(),
            secret: None,
        },
        None,
    )
    .await
    .map_err(|f| anyhow::anyhow!("{}", f.message))?;
    let address = std::env::var(var("ADDRESS")).unwrap_or_default();
    let address = address.trim();
    let url = if address.is_empty() || address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    println!("Made {org}, {email} its first admin.");
    if url.is_empty() {
        println!("Next, in {APP}: Settings › {PDM}, this server's address, then Sign In.");
    } else {
        println!("Next, in {APP}: Settings › {PDM}, server {url}, then Sign In.");
    }
    Ok(())
}
