//! The script the server runs once as it first starts (cloud-init's user
//! data): it asks the image for its own `compose.yaml` and `.env`
//! (`compose`, `init`, with the flags the choices make), so the app holds a
//! copy of neither, then starts the compose.
//!
//! DigitalOcean keeps user data and serves it to the Droplet's metadata
//! service, which anything on the Droplet can read. So only what must be
//! made before the server goes in: the setup secret (spent once the
//! organisation is made), the image's pull credential while it is private,
//! and the managed database's connection string or the Spaces key when
//! chosen. `init` makes every other secret on the Droplet, and the admin's
//! password never goes in.

use crate::choices::{Choices, Database, Files};
use cad_brand::{APP, PDM, PDM_ID, SERVER_PROGRAM};

/// DigitalOcean's limit on user data (its Droplets reference: plain text,
/// at most 64 KiB).
pub const LIMIT: usize = 64 * 1024;
/// Compose reads `configs`' inline `content`, which the compose uses for
/// Caddy's and Garage's files, from this version (Docker's Compose
/// reference).
pub const COMPOSE_AT_LEAST: &str = "2.23.1";

/// What only the app has, put in the first-boot data.
pub struct Secrets<'a> {
    /// The server's image, `ghcr.io/<account>/<pdm>-server:<version>`.
    pub image: &'a str,
    /// The registry, user and token that pull it while it is private.
    pub pull: Option<(&'a str, &'a str, &'a str)>,
    /// Made by the app, for Create your account.
    pub setup_secret: &'a str,
    /// The managed database's connection string, `?sslmode=require`.
    pub database_url: Option<&'a str>,
    /// The Spaces bucket: endpoint, region, name, key, secret.
    pub spaces: Option<(&'a str, &'a str, &'a str, &'a str, &'a str)>,
}

/// A word for a shell, single-quoted.
fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The address the server is set up for: the domain, else the IP alone,
/// over https either way.
pub fn address(c: &Choices, ip: &str) -> String {
    match c.domain() {
        Some(d) => format!("https://{d}"),
        None => format!("https://{ip}"),
    }
}

/// The script, for the server whose reserved IP is `ip`. Err when it is
/// over DigitalOcean's limit.
pub fn user_data(c: &Choices, ip: &str, s: &Secrets) -> Result<String, String> {
    let up = PDM_ID.to_uppercase();
    let mut flags = Vec::new();
    if c.files == Files::Server {
        flags.push("--local-store");
    }
    if c.database == Database::Managed {
        flags.push("--managed-database");
    }
    let flags = flags.join(" ");
    let mut set = vec![(format!("{up}_SETUP_SECRET"), s.setup_secret.to_owned())];
    if let Some(url) = s.database_url {
        set.push((format!("{up}_DATABASE_URL"), url.to_owned()));
    }
    if let Some((endpoint, region, bucket, key, secret)) = s.spaces {
        for (k, v) in [
            ("S3_ENDPOINT", endpoint),
            ("S3_REGION", region),
            ("S3_BUCKET", bucket),
            ("S3_KEY_ID", key),
            ("S3_SECRET", secret),
        ] {
            set.push((format!("{up}_{k}"), v.to_owned()));
        }
    }
    // each value written whole by a line of its own: no sed, no quoting
    // inside a pattern
    let set_lines: String = set
        .iter()
        .map(|(k, v)| format!("set_env {} {}\n", sq(k), sq(v)))
        .collect();
    let login = match s.pull {
        Some((registry, user, token)) => format!(
            "printf '%s' {} | docker login {} -u {} --password-stdin\n",
            sq(token),
            sq(registry),
            sq(user)
        ),
        None => String::new(),
    };
    let script = format!(
        r#"#!/bin/bash
# {PDM}'s server, set up by {APP}: run once by cloud-init as
# this machine first starts. What it did is in /var/log/{PDM_ID}-setup.log.
set -euo pipefail
exec >>/var/log/{PDM_ID}-setup.log 2>&1
image={image}
dir=/opt/{PDM_ID}
mkdir -p "$dir"
cd "$dir"

# Compose reads the compose's inline files from {COMPOSE_AT_LEAST}
need={COMPOSE_AT_LEAST}
have=$(docker compose version --short 2>/dev/null || echo 0)
if [ "$(printf '%s\n%s\n' "$need" "$have" | sort -V | head -n 1)" != "$need" ]; then
  apt-get update -q
  apt-get install -y -q docker-compose-plugin
fi

{login}docker run --rm "$image" compose {flags} > compose.yaml
# never written over: its passwords are its volumes'
[ -e .env ] || docker run --rm "$image" init --address {address} {flags} > .env
chmod 600 .env

# a value in .env, written whole
set_env() {{
  grep -v "^$1=" .env > .env.new || true
  printf '%s=%s\n' "$1" "$2" >> .env.new
  mv .env.new .env
  chmod 600 .env
}}
{set_lines}
docker compose up -d
echo "{PDM}'s server started; the organisation is made from {APP} ({SERVER_PROGRAM} setup)"
"#,
        image = sq(s.image),
        address = sq(&address(c, ip)),
    );
    if script.len() > LIMIT {
        return Err(format!(
            "the first-boot script is {} bytes, over DigitalOcean's {LIMIT}",
            script.len()
        ));
    }
    Ok(script)
}
