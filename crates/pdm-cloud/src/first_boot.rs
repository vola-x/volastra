//! The script the server runs once as it first starts (cloud-init's user
//! data): it asks the image for its own `compose.yaml` and `.env`
//! (`compose`, `init`, with the flags the choices make) and for what updates
//! it later (`updater`), so the app holds a copy of none, then starts the
//! compose.
//!
//! DigitalOcean keeps user data and serves it to the Droplet's metadata
//! service, which anything on the Droplet can read. So only what must be
//! made before the server goes in: the setup secret (spent once the
//! organisation is made), the image's pull credential while it is private,
//! and the managed database's connection string or the Spaces key when
//! chosen. `init` makes every other secret on the Droplet, and the admin's
//! password never goes in.
//!
//! While it runs, the script says which part it is on, for the app to show: one
//! line on port 80 ([`PAGE`], read by [`crate::Heard::read`]), until Caddy takes
//! the port. Anyone can read it, so it names the part and nothing more.
//!
//! A part that fails leaves the page up, saying where, and the whole is tried
//! again after [`AGAIN`] seconds, until it is done: Retry in the app waits for
//! that. So each line must be safe to run twice.

use crate::choices::{Choices, Database, Files};
use cad_brand::{APP, PDM, PDM_ID, SERVER_PROGRAM};

/// How the script's page begins, before the part.
pub const PAGE: &str = concat!(cad_brand::pdm_id!(), "-setup ");
/// Seconds from a try that failed to the next.
pub const AGAIN: u64 = 20;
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
    // asked of the domain's own name servers, which keep no answer: Caddy asks
    // for its certificate once the name is found, as one that fails waits longer
    // each time, and a few make Let's Encrypt refuse for an hour
    let name_waits = match c.domain() {
        Some(d) => format!(
            r#"say name
domain={domain}
found() {{
  local zone=$domain servers= s
  while [ -z "$servers" ] && [ "$zone" != "${{zone#*.}}" ]; do
    servers=$(dig +short +time=3 +tries=2 NS "$zone" || true)
    zone=${{zone#*.}}
  done
  for s in $servers; do
    dig +short +time=3 +tries=1 A "$domain" "@$s" | grep -qxF {ip} && return 0
  done
  return 1
}}
if command -v dig >/dev/null; then
  until found; do sleep 4; done
fi
"#,
            domain = sq(d),
            ip = sq(ip),
        ),
        None => String::new(),
    };
    let script = format!(
        r#"#!/bin/bash
# {PDM}'s server, set up by {APP}: run once by cloud-init as
# this machine first starts. What it did is in /var/log/{PDM_ID}-setup.log.
set -euo pipefail
if [ "${{1-}}" != try ]; then
  until bash "$0" try; do sleep {AGAIN}; done
  exit
fi
exec >>/var/log/{PDM_ID}-setup.log 2>&1
image={image}
dir=/opt/{PDM_ID}
mkdir -p "$dir"
cd "$dir"

# the page that says which part this is on, served by a user of its own with no
# rights but the port
page=/run/{PDM_ID}-setup
mkdir -p "$page"
say() {{
  part="$*"
  printf '{PAGE}%s\n' "$part" > "$page/next"
  chmod 644 "$page/next"
  mv "$page/next" "$page/index.html"
}}
say download
trap '[ $? = 0 ] || say "stopped $part"' EXIT
systemd-run --quiet --collect --unit={PDM_ID}-setup-page -p DynamicUser=yes \
  -p AmbientCapabilities=CAP_NET_BIND_SERVICE -p ProtectSystem=strict -p ProtectHome=yes \
  python3 -I -m http.server 80 --directory "$page" || true

# the image's own firewall, ufw, lets in SSH alone and holds the ports Docker
# publishes to its forwarding rules (`route`): the web's opened in both, for the
# page, and for Caddy's certificate later
if command -v ufw >/dev/null; then
  for port in 80/tcp 443/tcp 443/udp; do
    ufw allow "$port"
    ufw route allow proto "${{port#*/}}" from any to any port "${{port%/*}}"
  done
fi

# Compose reads the compose's inline files from {COMPOSE_AT_LEAST}
need={COMPOSE_AT_LEAST}
have=$(docker compose version --short 2>/dev/null || echo 0)
if [ "$(printf '%s\n%s\n' "$need" "$have" | sort -V | head -n 1)" != "$need" ]; then
  apt-get update -q
  apt-get install -y -q docker-compose-plugin
fi

{login}docker run --rm "$image" updater > update.sh
bash update.sh install {flags}
docker run --rm "$image" compose {flags} --updater > compose.yaml
# never written over, as its passwords are its volumes', and only there once whole
if [ ! -e .env ]; then
  docker run --rm "$image" init --address {address} {flags} > .env.new
  chmod 600 .env.new
  mv .env.new .env
fi

# a value in .env, written whole
set_env() {{
  grep -v "^$1=" .env > .env.new || true
  printf '%s=%s\n' "$1" "$2" >> .env.new
  mv .env.new .env
  chmod 600 .env
}}
{set_lines}
# every image at once, counted as each is in
images=$(docker compose config --images | sort -u)
total=$(echo "$images" | wc -l)
got=0
say download $got $total
for i in $images; do
  docker pull -q "$i" &
done
while [ $got -lt $total ]; do
  wait -n
  got=$((got + 1))
  say download $got $total
done
if docker compose config --services | grep -qx postgres; then
  say database
  docker compose up -d --wait postgres
fi
say program
docker compose up -d server
{name_waits}# the port is Caddy's from here
systemctl stop {PDM_ID}-setup-page || true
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
