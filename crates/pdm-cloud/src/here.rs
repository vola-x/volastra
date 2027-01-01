//! Imbrex on this computer: the compose a cloud server runs (the image's
//! own `compose --local-store` and `init`), run in whichever
//! Docker-compatible engine is already installed here, with an override
//! that names the project apart and puts Caddy on this computer's loopback
//! alone, as `scripts/server-dev.sh` does, or on every address of this
//! computer for the computers on its network ([`Reach`]).
//!
//! - [`find`]: the engine, read from what answers (`docker info` and
//!   `docker compose version`), never from a product's name: Docker
//!   Desktop, Rancher Desktop, OrbStack, Colima and Podman's Docker socket
//!   alike. Installed but not running, and refusing this account, are said
//!   apart from not installed, with what starts it or lets the account in
//!   (`engine.rs`).
//! - [`Install`]: the folder holding the install's three files
//!   (`compose.yaml`, `.env`, [`OVERRIDE`]); the database and the files are
//!   in the engine's volumes, named by the project.
//! - [`run`]: Download Imbrex and the compose started, the build's first two
//!   steps; the app waits for the server, then makes the account and signs
//!   in, as it does for a cloud.
//!
//! Every call to `docker` has a time limit and blocks: the app runs them off
//! its UI thread.

use crate::engine::{Allow, Start};
use crate::plan::StepKind;
use crate::run::{Build, StepState};
use cad_brand::{PDM_ID, app, pdm};
use cad_words::pdm_cloud::here as words;
use cad_words::{Text, app};
use std::io::Read as _;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A Docker-compatible engine that answers: its `docker`, the context that
/// answered when it is not the current one (every call then names it), and
/// the product as people call it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    pub docker: PathBuf,
    pub context: Option<String>,
    pub name: String,
    /// Compose as a program of its own, beside `docker`, where `docker
    /// compose` does not find it: Rancher Desktop puts its compose plugin in
    /// `~/.rd/bin` and links it into `~/.docker/cli-plugins` only where
    /// nothing is linked there yet.
    pub compose: Option<PathBuf>,
}

/// What [`find`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// `docker info` and `docker compose version` answer.
    Ready(Engine),
    /// Installed, `docker compose` with it, but its engine not running.
    /// `start` is how it is started, where this app can.
    Stopped { name: String, start: Option<Start> },
    /// Installed, and closed to this account: what lets it in.
    Refused { name: String, allow: Allow },
    /// No Docker-compatible engine with `docker compose` is installed.
    Missing,
}

impl Found {
    /// The engine's name, as it is matched with the one a server was set up
    /// in.
    fn name(&self) -> Option<&str> {
        match self {
            Found::Ready(e) => Some(&e.name),
            Found::Stopped { name, .. } | Found::Refused { name, .. } => Some(name),
            Found::Missing => None,
        }
    }

    /// What must be done before it can be used: none once it
    /// answers, and none where nothing is installed.
    pub fn must(&self) -> Option<Text> {
        match self {
            Found::Stopped { name, start } => {
                let product = start.as_ref().map_or(name, |s| &s.product);
                Some(words::product_must_be_started(product))
            }
            Found::Refused { name, allow } => Some(allow.title(name)),
            Found::Ready(_) | Found::Missing => None,
        }
    }
}

/// The override's first line: what marks a folder as this install's.
const HEAD: &str = concat!("# ", app!(), "'s install of ", pdm!(), " on this computer");
/// The override's name in the folder.
pub const OVERRIDE: &str = "compose.local.yaml";
/// How long a quick question of `docker` may take.
const ASK: Duration = Duration::from_secs(20);
/// How long a download may take (the images are a few hundred MB).
const DOWNLOAD: Duration = Duration::from_secs(20 * 60);
/// How long the compose may take to start or stop.
const START: Duration = Duration::from_secs(5 * 60);

/// A program's file name here: Windows' are `docker.exe`, and a bare
/// `docker` there is not one Windows can run.
fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// Where `docker` is put by the engines that put it outside `PATH` (an
/// app opened from the Finder has a short `PATH`), after `PATH`'s own.
fn candidates(home: Option<&Path>) -> Vec<PathBuf> {
    let docker = program("docker");
    let mut out: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.join(&docker)).collect())
        .unwrap_or_default();
    if cfg!(windows) {
        out.extend(crate::engine::windows_dockers());
    }
    let mut fixed = vec![
        PathBuf::from("/usr/local/bin/docker"),
        PathBuf::from("/opt/homebrew/bin/docker"),
        PathBuf::from("/Applications/Docker.app/Contents/Resources/bin/docker"),
        PathBuf::from(
            "/Applications/Rancher Desktop.app/Contents/Resources/resources/darwin/bin/docker",
        ),
        PathBuf::from("/usr/bin/docker"),
    ];
    if let Some(h) = home {
        fixed.insert(0, h.join(".rd/bin/docker"));
        fixed.push(h.join(".docker/bin/docker"));
        fixed.push(h.join(".orbstack/bin/docker"));
    }
    out.extend(fixed);
    let mut seen = Vec::new();
    out.retain(|p| {
        let real = std::fs::canonicalize(p).ok();
        let keep = p.is_file() && real.as_ref().is_none_or(|r| !seen.contains(r));
        if let Some(r) = real {
            seen.push(r);
        }
        keep
    });
    out
}

/// `PATH` for `docker` and what it runs (its credential helper, its compose
/// plugin): its own folder and the engines' first.
fn path_for(docker: &Path) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = docker.parent().map(Path::to_path_buf).into_iter().collect();
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(h.join(".rd/bin"));
        dirs.push(h.join(".docker/bin"));
    }
    dirs.push("/usr/local/bin".into());
    dirs.push("/opt/homebrew/bin".into());
    dirs.push("/Applications/Docker.app/Contents/Resources/bin".into());
    if let Some(p) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&p));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

/// Why a command failed.
pub(crate) struct Failed {
    /// In a line: its last line of errors.
    pub why: Text,
    /// All of its errors.
    pub said: String,
    /// Whether it was stopped for taking too long.
    pub late: bool,
}

/// Runs `cmd` to its end within `within`: what it printed, or why it
/// failed (its last line of errors).
pub fn run_cmd(cmd: Command, within: Duration) -> Result<String, Text> {
    run_told(cmd, within).map_err(|f| f.why)
}

/// [`run_cmd`], with all it said as it failed.
pub(crate) fn run_told(mut cmd: Command, within: Duration) -> Result<String, Failed> {
    let what = Path::new(cmd.get_program())
        .file_stem()
        .map_or_else(|| "docker".into(), |s| s.to_string_lossy().into_owned());
    let failed = |why: Text| Failed {
        why,
        said: String::new(),
        late: false,
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // a group of its own: stopped for taking too long, docker takes the
    // compose plugin it runs with it, so a Retry never runs beside it
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    // Windows: docker is a console program and the app has no console, so
    // each call would flash a console window of its own; it runs without one,
    // its pipes as they are (cad-app's main.rs)
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| failed(app::what_and_why(&what, &e)))?;
    let read = |p: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut p) = p {
                let _ = p.read_to_string(&mut s);
            }
            s
        })
    };
    let out = read(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    let err = read(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    let until = Instant::now() + within;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                #[cfg(unix)]
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", &format!("-{}", child.id())])
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failed {
                    late: true,
                    ..failed(words::what_took_longer_than(&within.as_secs(), &what))
                });
            }
            Err(e) => return Err(failed(app::what_and_why(&what, &e))),
        }
    };
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if status.success() {
        Ok(out)
    } else {
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        Err(Failed {
            said: err,
            ..failed(if last.is_empty() {
                words::what_failed(&status, &what)
            } else {
                // the program's own words
                Text::verbatim(last)
            })
        })
    }
}

fn docker_cmd(docker: &Path, context: Option<&str>) -> Command {
    let mut c = Command::new(docker);
    if let Some(ctx) = context {
        c.arg("--context").arg(ctx);
    }
    c.env("PATH", path_for(docker));
    c
}

/// What the engine behind a `docker` came to.
enum Answer {
    Yes,
    /// It is there, and refuses this account.
    Refused,
    No,
}

/// Whether the engine behind `docker` (and `context`) answers.
fn answers(docker: &Path, context: Option<&str>) -> Answer {
    let mut c = docker_cmd(docker, context);
    c.args(["info", "--format", "{{.ServerVersion}}"]);
    match run_told(c, ASK) {
        Ok(v) if !v.trim().is_empty() => Answer::Yes,
        Err(f) if Allow::refused(&f.said) => Answer::Refused,
        _ => Answer::No,
    }
}

/// The product as people call it, from the context's name, else the
/// engine its endpoint reaches (a socket followed to where it links:
/// `/var/run/docker.sock` is whichever engine linked it last). Never from
/// where the `docker` asked is: every docker on the computer shares the
/// same contexts, so Rancher Desktop's docker reaches Docker Desktop's
/// engine through `desktop-linux` (the branch's review).
fn product(context: &str, endpoint: &str) -> String {
    let c = context.to_ascii_lowercase();
    let by_name = if c.starts_with("rancher") {
        Some("Rancher Desktop")
    } else if c.starts_with("orbstack") {
        Some("OrbStack")
    } else if c.starts_with("colima") {
        Some("Colima")
    } else if c.contains("podman") {
        Some("Podman")
    } else if c.starts_with("desktop-") {
        Some("Docker Desktop")
    } else {
        None
    };
    if let Some(name) = by_name {
        return name.to_owned();
    }
    let socket = endpoint.strip_prefix("unix://").unwrap_or(endpoint);
    // a link to a socket gone while its engine is stopped still names it
    let e = std::fs::canonicalize(socket)
        .or_else(|_| std::fs::read_link(socket))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| socket.to_owned());
    let name = if e.contains("/.rd/") || e.contains("rancher-desktop") {
        "Rancher Desktop"
    } else if e.contains("/.orbstack/") {
        "OrbStack"
    } else if e.contains("/.colima/") {
        "Colima"
    } else if e.contains("podman") {
        "Podman"
    } else if e.contains("/.docker/run/") || e.contains("Docker.app") {
        "Docker Desktop"
    } else {
        "Docker"
    };
    name.to_owned()
}

/// The context `docker` uses now, and each it knows with its endpoint.
fn contexts(docker: &Path) -> (String, Vec<(String, String)>) {
    let mut c = docker_cmd(docker, None);
    c.args([
        "context",
        "ls",
        "--format",
        "{{.Name}} {{.Current}} {{.DockerEndpoint}}",
    ]);
    let Ok(out) = run_cmd(c, ASK) else {
        return (String::new(), Vec::new());
    };
    let mut current = String::new();
    let mut all = Vec::new();
    for line in out.lines() {
        let mut w = line.split_whitespace();
        let (Some(name), now, endpoint) = (w.next(), w.next(), w.next()) else {
            continue;
        };
        if now == Some("true") {
            current = name.to_owned();
        }
        all.push((name.to_owned(), endpoint.unwrap_or_default().to_owned()));
    }
    (current, all)
}

/// The Docker-compatible engine on this computer: the first `docker` with
/// `docker compose` whose engine answers, in its current context or
/// another it knows (never switched: that context is named on each call).
pub fn find(home: Option<&Path>) -> Found {
    find_as(home, None)
}

/// [`find`], preferring the engine named `want` (the one a server was set
/// up in): with two installed, another that answers first never stands in
/// for it, and when it is stopped, it is the one said stopped (and the one
/// started). Another engine is answered only when `want` is not found at
/// all, for the caller to refuse.
pub fn find_as(home: Option<&Path>, want: Option<&str>) -> Found {
    let want = want.filter(|w| !w.trim().is_empty());
    let wanted = |name: &str| want.is_none_or(|w| w == name);
    // the one wanted, else the first (the current context's), unless that is
    // stopped with nothing here to start it and another refused this account
    let better = |new: &Found, had: &Found| {
        let is_wanted = |f: &Found| f.name().is_some_and(wanted);
        match (is_wanted(new), is_wanted(had)) {
            (true, false) => true,
            (false, true) => false,
            _ => {
                matches!(had, Found::Stopped { start: None, .. })
                    && matches!(new, Found::Refused { .. })
            }
        }
    };
    let mut waits: Option<Found> = None;
    let mut other: Option<Found> = None;
    let dockers = candidates(home);
    for docker in &dockers {
        let mut c = docker_cmd(docker, None);
        c.args(["compose", "version", "--short"]);
        let compose = if run_cmd(c, ASK).is_ok() {
            None
        } else {
            // the compose program beside it, run as a program of its own
            let beside = docker.with_file_name(program("docker-compose"));
            let mut c = Command::new(&beside);
            c.args(["version", "--short"]).env("PATH", path_for(docker));
            if !beside.is_file() || run_cmd(c, ASK).is_err() {
                continue;
            }
            Some(beside)
        };
        let (current, all) = contexts(docker);
        let endpoint_of = |name: &str| {
            all.iter()
                .find(|(n, _)| n == name)
                .map(|(_, e)| e.clone())
                .unwrap_or_default()
        };
        for ctx in std::iter::once(None).chain(
            all.iter()
                .filter(|(c, _)| *c != current)
                .map(|(c, _)| Some(c.as_str())),
        ) {
            let context = ctx.unwrap_or(&current);
            let endpoint = endpoint_of(context);
            let name = product(context, &endpoint);
            let waiting = match answers(docker, ctx) {
                Answer::Yes => {
                    let ready = Found::Ready(Engine {
                        docker: docker.clone(),
                        context: ctx.map(str::to_owned),
                        name: name.clone(),
                        compose: compose.clone(),
                    });
                    if wanted(&name) {
                        return ready;
                    }
                    other.get_or_insert(ready);
                    continue;
                }
                Answer::Refused => Found::Refused {
                    name,
                    allow: Allow::of(&endpoint),
                },
                Answer::No => Found::Stopped {
                    start: Start::of(&name, &endpoint, &dockers),
                    name,
                },
            };
            if waits.as_ref().is_none_or(|had| better(&waiting, had)) {
                waits = Some(waiting);
            }
        }
    }
    // the one wanted, waiting; else whatever answers, for the caller to
    // refuse; else the first waiting
    match waits {
        Some(f) if f.name().is_some_and(wanted) => f,
        f => other.or(f).unwrap_or(Found::Missing),
    }
}

impl Engine {
    fn command(&self) -> Command {
        docker_cmd(&self.docker, self.context.as_deref())
    }

    /// `docker <args>` within `within`.
    pub fn docker(&self, args: &[&str], within: Duration) -> Result<String, Text> {
        let mut c = self.command();
        c.args(args);
        run_cmd(c, within)
    }

    /// Whether `image` is in the engine already.
    pub fn has_image(&self, image: &str) -> bool {
        self.docker(&["image", "inspect", "--format", "{{.Id}}", image], ASK)
            .is_ok()
    }

    /// The newest image of `repository` in the engine (`docker image ls`
    /// lists the newest first): a server image built here
    /// (`scripts/server-image.sh`).
    pub fn newest_local(&self, repository: &str) -> Option<String> {
        self.docker(
            &[
                "image",
                "ls",
                repository,
                "--format",
                "{{.Repository}}:{{.Tag}}",
            ],
            ASK,
        )
        .ok()?
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.ends_with(":<none>"))
        .map(str::to_owned)
    }

    /// Whether `install`'s server runs `image` now, the same image by its
    /// ID rather than its tag: a rebuild at the same commit keeps the tag
    /// (`<commit>-dirty`) and is another image. False when the server is
    /// not running or either cannot be read.
    pub fn runs(&self, install: &Install, image: &str) -> bool {
        let first = |out: Result<String, Text>| {
            out.ok()?
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(str::to_owned)
        };
        let Some(container) = first(self.compose(install, &["ps", "-q", "server"], ASK)) else {
            return false;
        };
        let running = first(self.docker(&["inspect", "--format", "{{.Image}}", &container], ASK));
        let wanted = first(self.docker(&["image", "inspect", "--format", "{{.Id}}", image], ASK));
        running.is_some() && running == wanted
    }

    /// What `image` prints when run with `args`, then removed.
    fn print(&self, image: &str, args: &[&str]) -> Result<String, Text> {
        let mut all = vec!["run", "--rm", image];
        all.extend_from_slice(args);
        self.docker(&all, START)
    }

    /// `docker compose <args>` for `install`, its project named.
    pub fn compose(
        &self,
        install: &Install,
        args: &[&str],
        within: Duration,
    ) -> Result<String, Text> {
        let dir = install.folder.display().to_string();
        let main = install.folder.join("compose.yaml").display().to_string();
        let over = install.folder.join(OVERRIDE).display().to_string();
        let project = install.project();
        let mut all = vec![
            "--project-directory",
            dir.as_str(),
            "-f",
            main.as_str(),
            "-f",
            over.as_str(),
            "-p",
            project.as_str(),
        ];
        all.extend_from_slice(args);
        match &self.compose {
            // its own program: the context named as compose reads it
            Some(c) => {
                let mut cmd = Command::new(c);
                cmd.args(&all).env("PATH", path_for(&self.docker));
                if let Some(ctx) = &self.context {
                    cmd.env("DOCKER_CONTEXT", ctx);
                }
                run_cmd(cmd, within)
            }
            None => {
                let mut with = vec!["compose"];
                with.extend(all);
                self.docker(&with, within)
            }
        }
    }
}

/// A setting's name in `.env`: the PDM's id in capitals.
fn var(k: &str) -> String {
    format!("{}_{k}", PDM_ID.to_uppercase())
}

/// Which computers can connect to the install.
///
/// Caddy answers only at the address `.env` gives the server: the address
/// the files' signed URLs and the invitation links use, matched against
/// each request's Host. So an install reached from the network is reached
/// at its network address by every computer, this one too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// This computer alone: Caddy on its loopback, at `localhost`.
    ThisComputer,
    /// The computers on its network too: Caddy on every address of this
    /// computer, at this host (`192.168.1.20`, or this computer's name
    /// there). Every address, not the one: Docker refuses to start a
    /// container published on an address the computer does not have (yet:
    /// Wi-Fi joining after the engine starts).
    Network(String),
}

impl Reach {
    /// `typed` as the host computers on the network connect to: a private
    /// IPv4 address or a name, no scheme or port. None when it is neither,
    /// or an address on the internet, which plain http never goes to.
    pub fn network(typed: &str) -> Option<Reach> {
        let t = typed.trim();
        let t = t.strip_prefix("http://").unwrap_or(t).trim_end_matches('/');
        if let Ok(ip) = t.parse::<Ipv4Addr>() {
            return private_v4(ip).then(|| Reach::Network(t.to_owned()));
        }
        // a name: its labels letters, digits and hyphens
        let name = !t.is_empty()
            && t.len() <= 253
            && t.split('.').all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && !l.starts_with('-')
                    && !l.ends_with('-')
                    && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
            // all digits and dots is a mistyped address, not a name
            && !t.chars().all(|c| c.is_ascii_digit() || c == '.');
        name.then(|| Reach::Network(t.to_ascii_lowercase()))
    }

    /// The address the server is reached at on `port`. Plain http: the
    /// client allows it to this computer and to private addresses only.
    pub fn address(&self, port: u16) -> String {
        match self {
            Reach::ThisComputer => format!("http://localhost:{port}"),
            Reach::Network(host) => format!("http://{host}:{port}"),
        }
    }

    /// Where Caddy's port is published: the loopback, or every address.
    fn listen(&self) -> Ipv4Addr {
        match self {
            Reach::ThisComputer => Ipv4Addr::LOCALHOST,
            Reach::Network(_) => Ipv4Addr::UNSPECIFIED,
        }
    }
}

/// RFC 1918's, link-local, and the shared range a VPN such as Tailscale
/// hands out (100.64/10): the addresses `pdm_client::tls` lets plain
/// http go to.
fn private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
}

/// This computer's address on its network, when it is a private one: the
/// address its traffic leaves from. A UDP socket "connected" to an address
/// reserved for documentation sends nothing; the system only picks the
/// route, and so the address.
pub fn network_address() -> Option<String> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if private_v4(ip) => Some(ip.to_string()),
        _ => None,
    }
}

/// The install on this computer: a folder holding its compose, its `.env`
/// and the override; its data in the engine's volumes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub folder: PathBuf,
}

impl Install {
    pub fn new(folder: impl Into<PathBuf>) -> Install {
        Install {
            folder: folder.into(),
        }
    }

    fn env_file(&self) -> PathBuf {
        self.folder.join(".env")
    }

    /// Made by [`Install::write`]: its three files there, the override
    /// this install's own.
    pub fn is_made(folder: &Path) -> bool {
        let over = std::fs::read_to_string(folder.join(OVERRIDE)).unwrap_or_default();
        over.starts_with(HEAD)
            && folder.join("compose.yaml").is_file()
            && folder.join(".env").is_file()
    }

    /// The compose's project: its own name for this folder, so its
    /// containers and volumes never meet another install's
    /// (`scripts/server-dev.sh`'s).
    pub fn project(&self) -> String {
        // FNV-1a of the folder's path: the same folder, the same name
        let mut h: u32 = 0x811c_9dc5;
        for b in self.folder.display().to_string().bytes() {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
        format!("{PDM_ID}-here-{h:08x}")
    }

    /// The port Caddy listens on, as the override says it: published on
    /// the loopback (`127.0.0.1:7380:7380`) or on every address
    /// (`0.0.0.0:7380:7380`).
    pub fn port(&self) -> Option<u16> {
        let over = std::fs::read_to_string(self.folder.join(OVERRIDE)).ok()?;
        over.lines().find_map(|l| {
            let l = l.trim().trim_start_matches("- ").trim_matches('"');
            let rest = l
                .strip_prefix("127.0.0.1:")
                .or_else(|| l.strip_prefix("0.0.0.0:"))?;
            rest.split(':').next()?.parse().ok()
        })
    }

    /// Which computers can connect, as `.env`'s address says: this one
    /// alone at `localhost` (and an install made before there was a
    /// choice), else the computers on its network at that host.
    pub fn reach(&self) -> Reach {
        let Some(address) = self.env_value("ADDRESS") else {
            return Reach::ThisComputer;
        };
        let rest = address.split("://").nth(1).unwrap_or(&address);
        let host = rest.split('/').next().unwrap_or_default();
        let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
        if host.eq_ignore_ascii_case("localhost") || host.starts_with("127.") {
            Reach::ThisComputer
        } else {
            Reach::Network(host.to_owned())
        }
    }

    /// A value of `.env`.
    fn env_value(&self, key: &str) -> Option<String> {
        let env = std::fs::read_to_string(self.env_file()).ok()?;
        let k = format!("{}=", var(key));
        env.lines()
            .find_map(|l| l.strip_prefix(&k))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    }

    /// The setup secret `init` made, which Make your account sends.
    pub fn setup_secret(&self) -> Option<String> {
        self.env_value("SETUP_SECRET")
    }

    /// The image the compose runs.
    pub fn image(&self) -> Option<String> {
        self.env_value("IMAGE")
    }

    /// Writes the install for `image` on `port`, reached as `reach` says:
    /// the compose as the image prints it, the `.env` once (its passwords
    /// and keys are the volumes'), the image to run and the address in it,
    /// and the override.
    pub fn write(
        &self,
        engine: &Engine,
        image: &str,
        port: u16,
        reach: &Reach,
    ) -> Result<(), Text> {
        let shown = self.folder.display();
        std::fs::create_dir_all(&self.folder).map_err(|e| app::what_and_why(&shown, &e))?;
        let compose = engine.print(image, &["compose", "--local-store"])?;
        std::fs::write(self.folder.join("compose.yaml"), compose)
            .map_err(|e| app::what_and_why(&shown, &e))?;
        let env_file = self.env_file();
        let address = reach.address(port);
        let env = if env_file.is_file() {
            std::fs::read_to_string(&env_file).map_err(|e| app::what_and_why(&shown, &e))?
        } else {
            engine.print(image, &["init", "--local-store", "--address", &address])?
        };
        // the image to run (the one downloaded), and the address: the
        // reach chosen at a Set Up again over an install made before
        let env = with_value(&env, "IMAGE", image);
        let env = with_value(&env, "ADDRESS", &address);
        write_private(&env_file, &env).map_err(|e| app::what_and_why(&shown, &e))?;
        let said = match reach {
            Reach::ThisComputer => "this\n# computer's loopback alone",
            Reach::Network(_) => {
                "every\n# address of this computer, for the computers on its network"
            }
        };
        let over = format!(
            "{HEAD}: a project of its own, and Caddy on {said}, on a port of its own.\n\
             name: {project}\n\
             services:\n  caddy:\n    ports: !override\n      - \"{listen}:{port}:{port}\"\n",
            listen = reach.listen(),
            project = self.project(),
        );
        std::fs::write(self.folder.join(OVERRIDE), over).map_err(|e| app::what_and_why(&shown, &e))
    }

    /// Stops the compose and deletes it, its volumes (the database and the
    /// files) with it, then the install's files and its folder when empty.
    /// The database's copies from before each update (`backups/`) stay, and
    /// the app says where. Refused unless the folder is this install's.
    pub fn delete(&self, engine: &Engine) -> Result<(), Text> {
        if !Install::is_made(&self.folder) {
            return Err(words::folder_is_not_the_servers(&self.folder.display()));
        }
        engine.compose(self, &["down", "--volumes", "--remove-orphans"], START)?;
        // the override last: a delete that stops partway is still this
        // install's, and can be tried again
        for f in ["compose.yaml", ".env", OVERRIDE] {
            let p = self.folder.join(f);
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| app::what_and_why(&p.display(), &e))?;
            }
        }
        let _ = std::fs::remove_dir(&self.folder);
        Ok(())
    }
}

/// `env` with `key`'s line set to `value`, added at its end when it has none.
fn with_value(env: &str, key: &str, value: &str) -> String {
    let key = format!("{}=", var(key));
    let line = format!("{key}{value}");
    if env.lines().any(|l| l.starts_with(&key)) {
        env.lines()
            .map(|l| {
                if l.starts_with(&key) {
                    line.as_str()
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    } else {
        format!("{env}\n{line}\n")
    }
}

/// `text` written where only this user reads it, from the moment the file
/// exists: `.env` holds passwords, a database copy everyone's accounts.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())?;
    // one there before keeps its mode as it is opened: made private too
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// A folder only this user opens.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        b.mode(0o700);
        b.create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    b.create(dir)
}

/// A port on this computer's loopback that nothing listens on, from `from`:
/// never the ports of `scripts/server-dev.sh`. Asked of the loopback for an
/// install on the network too: a listener on every address can have the
/// system's firewall ask whether this app may accept connections (as
/// macOS's and Windows' do; not tried here), which it never does: the
/// engine publishes the port.
pub fn free_port(from: u16) -> u16 {
    const TAKEN: &[u16] = &[7341, 8091, 8491];
    (from..from.saturating_add(200))
        .filter(|p| !TAKEN.contains(p))
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .unwrap_or(from)
}

fn lock(b: &Arc<Mutex<Build>>) -> std::sync::MutexGuard<'_, Build> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a step does, off the async thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Text> + Send + 'static,
) -> Result<T, Text> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(words::SETUP_STOPPED_UNEXPECTEDLY.into()))
}

/// Download Imbrex and Start the server's compose: the image downloaded
/// unless it is here (one built here never is), the install written, the
/// other images downloaded, the compose started. Each step done is not
/// done again on a retry. Start the server stays running: the app marks it
/// done once the server answers.
pub async fn run(
    engine: Engine,
    install: Install,
    image: String,
    port: u16,
    reach: Reach,
    build: Arc<Mutex<Build>>,
) -> Result<(), Text> {
    let step = |kind: StepKind| {
        let mut b = lock(&build);
        if b.done(kind) {
            return None;
        }
        let since = Instant::now();
        b.set(kind, StepState::Running { since });
        Some(since)
    };
    let fail = |kind: StepKind, why: &Text| {
        lock(&build).set(kind, StepState::Failed(why.clone()));
    };
    if let Some(since) = step(StepKind::Download) {
        let (e, i, img) = (engine.clone(), install.clone(), image.clone());
        let r = blocking(move || {
            if !e.has_image(&img) {
                e.docker(&["pull", &img], DOWNLOAD)?;
            }
            i.write(&e, &img, port, &reach)?;
            // the others the compose runs (Caddy, Postgres, Garage): the
            // server's own is here already, and may be one built here
            e.compose(&i, &["pull", "--policy", "missing", "--quiet"], DOWNLOAD)?;
            Ok(())
        })
        .await;
        match r {
            Ok(()) => lock(&build).set(
                StepKind::Download,
                StepState::Done {
                    took: since.elapsed(),
                },
            ),
            Err(e) => {
                fail(StepKind::Download, &e);
                return Err(e);
            }
        }
    }
    if !lock(&build).done(StepKind::Start) {
        let since = Instant::now();
        lock(&build).set(StepKind::Start, StepState::Running { since });
        let (e, i) = (engine.clone(), install.clone());
        if let Err(e) = blocking(move || e.compose(&i, &["up", "--detach"], START)).await {
            fail(StepKind::Start, &e);
            return Err(e);
        }
    }
    Ok(())
}

/// Starts the install's compose again (Start Server).
pub fn start(engine: &Engine, install: &Install) -> Result<(), Text> {
    engine
        .compose(install, &["up", "--detach"], START)
        .map(|_| ())
}

/// Stops the install's compose, its data kept (Stop Server).
pub fn stop(engine: &Engine, install: &Install) -> Result<(), Text> {
    engine.compose(install, &["stop"], START).map(|_| ())
}

// Update Server moves the install to another image in three steps, each
// its own call so the app can say which one runs:
// `pull` (unless `Engine::has_image`), `back_up`, then `switch`, which
// starts the compose on it (the server migrates its database as it starts).

/// `image` downloaded into the engine (Update Server's first step).
pub fn pull(engine: &Engine, image: &str) -> Result<(), Text> {
    engine.docker(&["pull", image], DOWNLOAD).map(|_| ())
}

/// A copy of the install's database (Update Server's second step), as the
/// server's update before it kept one: the new server migrates it as it
/// starts, which cannot be undone. In backups/ in the install's folder,
/// private to the user; where it is.
pub fn back_up(engine: &Engine, install: &Install) -> Result<PathBuf, Text> {
    let id = cad_brand::PDM_ID;
    engine.compose(install, &["up", "--detach", "--wait", "postgres"], START)?;
    let dump = engine.compose(
        install,
        &["exec", "-T", "postgres", "pg_dump", "-U", id, id],
        DOWNLOAD,
    )?;
    let dir = install.folder.join("backups");
    private_dir(&dir).map_err(|e| app::what_and_why(&dir.display(), &e))?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let at = dir.join(format!("before-update-{secs}.sql"));
    write_private(&at, &dump).map_err(|e| app::what_and_why(&at.display(), &e))?;
    Ok(at)
}

/// The `.env` told `image` and the compose started on it (Update
/// Server's third step), reached as it was.
pub fn switch(engine: &Engine, install: &Install, image: &str) -> Result<(), Text> {
    let port = install
        .port()
        .ok_or_else(|| words::the_port_could_not_be_read(&install.folder.display()))?;
    install.write(engine, image, port, &install.reach())?;
    engine
        .compose(install, &["up", "--detach"], START)
        .map(|_| ())
}

/// The harness's: the first two steps played at `pace` seconds each,
/// nothing run; with `fail`, Start the server fails.
pub async fn run_recorded(build: Arc<Mutex<Build>>, pace: f32, fail: bool) -> Result<(), Text> {
    for kind in [StepKind::Download, StepKind::Start] {
        if lock(&build).done(kind) {
            continue;
        }
        let since = Instant::now();
        lock(&build).set(kind, StepState::Running { since });
        tokio::time::sleep(Duration::from_secs_f32(pace)).await;
        if fail && kind == StepKind::Start {
            // the harness's, in English
            let why = Text::verbatim(
                "The server did not respond at http://localhost:7380 within 3 minutes (recorded)",
            );
            lock(&build).set(kind, StepState::Failed(why.clone()));
            return Err(why);
        }
        if kind == StepKind::Download {
            lock(&build).set(
                kind,
                StepState::Done {
                    took: since.elapsed(),
                },
            );
        }
    }
    Ok(())
}
