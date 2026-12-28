//! What starts a container engine that is installed and not running, and
//! what lets an account use one that refused it. `here::find` asks here.
//!
//! - macOS: the product's application, by its name (`open -a`).
//! - Windows: the product's program, found from where its `docker.exe` is,
//!   else where its installer puts it.
//! - Linux: Docker's systemd service. `systemctl start` asks for an
//!   administrator's password through the desktop's own prompt (polkit). It
//!   is never enabled: whether Docker starts with the computer is the
//!   person's choice. A rootless Docker's service and Docker Desktop's are
//!   the account's own and ask for nothing; Rancher Desktop is a program.
//!
//! Every platform's way compiles on all of them (`cfg!`, not `#[cfg]`),
//! but for what only Unix has (a file's group).

use crate::here::{Failed, run_cmd, run_told};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How long a quick question of the system may take.
const ASK: Duration = Duration::from_secs(20);
/// How long a start may take: the password typed, then the service up.
const START: Duration = Duration::from_secs(5 * 60);
/// How long systemd's call may wait while the password is typed, its own
/// limit being 25 s (its documentation's).
const PASSWORD: &str = "240";

/// How an engine that is installed and not running is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// The product it starts, as people call it.
    pub product: String,
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// macOS: the application of this name.
    MacApp(String),
    /// The product's own program (Windows; Rancher Desktop on Linux).
    Program(PathBuf),
    /// Linux: systemd's service, the computer's or the account's `own`.
    Service { unit: &'static str, own: bool },
}

impl Start {
    /// How the engine called `name`, behind `endpoint`, is started: none
    /// where this app does not know how. `dockers` are the `docker`s on this
    /// computer, which on Windows say where the products are.
    pub(crate) fn of(name: &str, endpoint: &str, dockers: &[PathBuf]) -> Option<Start> {
        if cfg!(windows) {
            return windows(name, dockers);
        }
        let how = if cfg!(target_os = "macos") {
            mac_app(name)
        } else {
            linux(name, endpoint)
        }?;
        Some(Start {
            product: name.to_owned(),
            how,
        })
    }

    /// The button's words.
    pub fn label(&self) -> String {
        match self.how {
            How::MacApp(_) | How::Program(_) => format!("Open {}", self.product),
            How::Service { .. } => format!("Start {}", self.product),
        }
    }

    /// Whether it is a service, which opens no window of its own.
    pub fn is_service(&self) -> bool {
        matches!(self.how, How::Service { .. })
    }

    /// Whether starting it asks for an administrator's password.
    pub fn asks_password(&self) -> bool {
        matches!(self.how, How::Service { own: false, .. })
    }

    /// Starts it. An application is opened and not waited for; a service is
    /// waited for, its password typed first.
    pub fn run(&self) -> Result<(), String> {
        let product = &self.product;
        match &self.how {
            How::MacApp(app) => {
                let mut c = Command::new("/usr/bin/open");
                c.args(["-a", app]);
                run_cmd(c, ASK)
                    .map(drop)
                    .map_err(|e| format!("{product} could not be opened: {e}"))
            }
            How::Program(path) => {
                let mut c = Command::new(path);
                c.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                // a group of its own: it outlives the app, and a Ctrl-C in
                // the terminal that started the app does not reach it
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt as _;
                    c.process_group(0);
                }
                let mut child = c
                    .spawn()
                    .map_err(|e| format!("{product} could not be opened: {e}"))?;
                std::thread::spawn(move || child.wait());
                Ok(())
            }
            How::Service { unit, own } => {
                let mut c = systemctl(*own);
                c.args(["start", unit]).env("SYSTEMD_BUS_TIMEOUT", PASSWORD);
                run_told(c, START)
                    .map(drop)
                    .map_err(|e| not_started(product, unit, *own, &e))
            }
        }
    }
}

/// Why a service did not start, from what `systemctl` said (in English,
/// `LC_ALL=C`), with what to do about it.
fn not_started(product: &str, unit: &str, own: bool, why: &Failed) -> String {
    let said = why.said.to_lowercase();
    let service = unit.strip_suffix(".service").unwrap_or(unit);
    let user = if own { "--user " } else { "" };
    if said.contains("interactive authentication") {
        // no polkit agent in this session: nothing to ask with
        format!(
            "This desktop cannot ask for an administrator's password. Run sudo systemctl start {service} in a terminal."
        )
    } else if said.contains("access denied") || said.contains("permission denied") {
        format!("{product} was not started. Starting it needs an administrator's password.")
    } else if said.contains("timed out") || why.late {
        format!("{product} took too long to start. Try again.")
    } else if said.contains("job for") {
        format!(
            "{product} could not be started. Run systemctl {user}status {service} in a terminal to see why."
        )
    } else {
        format!("{product} could not be started: {}", why.why)
    }
}

fn systemctl(own: bool) -> Command {
    let mut c = Command::new("systemctl");
    if own {
        c.arg("--user");
    }
    c.env("LC_ALL", "C");
    c
}

/// Whether systemd has `unit`.
fn loaded(unit: &str, own: bool) -> bool {
    let mut c = systemctl(own);
    c.args(["show", "--property=LoadState", "--value", unit]);
    run_cmd(c, ASK).is_ok_and(|s| s.trim() == "loaded")
}

fn linux(name: &str, endpoint: &str) -> Option<How> {
    let service =
        |unit: &'static str, own: bool| loaded(unit, own).then_some(How::Service { unit, own });
    match name {
        // a rootless Docker's socket is in the account's own runtime folder
        "Docker" => service("docker.service", endpoint.contains("/run/user/")),
        "Docker Desktop" => service("docker-desktop.service", true),
        "Rancher Desktop" => std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths)
            .chain([PathBuf::from("/opt/rancher-desktop")])
            .map(|d| d.join("rancher-desktop"))
            .find(|p| p.is_file())
            .map(How::Program),
        _ => None,
    }
}

/// The application of a product, where it is one and is installed: a docker
/// from Homebrew with no engine would otherwise open an app that is not
/// there and wait for it.
fn mac_app(name: &str) -> Option<How> {
    let app = match name {
        "Docker Desktop" => "Docker",
        "Rancher Desktop" | "OrbStack" => name,
        _ => return None,
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    [
        Some(PathBuf::from("/Applications")),
        home.map(|h| h.join("Applications")),
    ]
    .into_iter()
    .flatten()
    .any(|d| d.join(format!("{app}.app")).is_dir())
    .then(|| How::MacApp(app.to_owned()))
}

/// A product on Windows: its name, its program, and the folders its
/// installer uses, for everyone and for one account.
struct Product {
    name: &'static str,
    program: &'static str,
    folders: [(&'static str, &'static str); 2],
}

const RANCHER: Product = Product {
    name: "Rancher Desktop",
    program: "Rancher Desktop.exe",
    folders: [
        ("ProgramFiles", "Rancher Desktop"),
        ("LOCALAPPDATA", r"Programs\Rancher Desktop"),
    ],
};
const DOCKER: Product = Product {
    name: "Docker Desktop",
    program: "Docker Desktop.exe",
    folders: [
        ("ProgramFiles", r"Docker\Docker"),
        ("LOCALAPPDATA", r"Programs\DockerDesktop"),
    ],
};

impl Product {
    /// The folders its installer uses, on this computer.
    fn installed_at(&self) -> impl Iterator<Item = PathBuf> {
        self.folders
            .into_iter()
            .filter_map(|(var, folder)| Some(PathBuf::from(std::env::var_os(var)?).join(folder)))
    }

    /// Its program: in a folder over one of `dockers`, wherever it was
    /// installed, else in its installer's folders. The outermost folder
    /// first: Docker Desktop has another program of its launcher's name in
    /// `resources`, nearer its `docker.exe`.
    fn find(&self, dockers: &[PathBuf]) -> Option<PathBuf> {
        let over = dockers.iter().flat_map(|d| {
            let real = std::fs::canonicalize(d).unwrap_or_else(|_| d.clone());
            [d.clone(), real]
                .iter()
                .flat_map(|p| {
                    let mut folders: Vec<_> =
                        p.ancestors().skip(1).map(Path::to_path_buf).collect();
                    folders.reverse();
                    folders
                })
                .collect::<Vec<_>>()
        });
        over.chain(self.installed_at())
            .map(|f| f.join(self.program))
            .find(|p| p.is_file())
    }
}

/// Docker on Windows reaches its engine through a pipe that does not name
/// the product (`docker_engine`): called "Docker", it is Rancher Desktop's
/// where that is installed, as Docker Desktop names a context of its own.
fn windows(name: &str, dockers: &[PathBuf]) -> Option<Start> {
    let products: &[Product] = match name {
        "Rancher Desktop" => &[RANCHER],
        "Docker Desktop" => &[DOCKER],
        "Docker" => &[RANCHER, DOCKER],
        _ => &[],
    };
    products.iter().find_map(|p| {
        Some(Start {
            product: p.name.to_owned(),
            how: How::Program(p.find(dockers)?),
        })
    })
}

/// Where `docker.exe` is in the products' own folders: their installers put
/// it in `PATH`, which an app started before the install does not have.
pub(crate) fn windows_dockers() -> Vec<PathBuf> {
    let exe = |p: Product, inside: &str| {
        p.installed_at()
            .map(|f| f.join(inside).join("docker.exe"))
            .collect::<Vec<_>>()
    };
    let mut out = exe(RANCHER, r"resources\resources\win32\bin");
    out.extend(exe(DOCKER, r"resources\bin"));
    out
}

/// What lets an account use an engine that refused it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allow {
    /// Linux: the account joins the group its socket is open to.
    Join { group: String },
    /// Linux: the account is in that group from its next login.
    LogIn,
    /// Windows: another account's engine, or Docker Desktop's group.
    Windows,
    /// Anything else: an administrator's to sort out.
    Ask,
}

impl Allow {
    /// Whether `said`, what `docker` said as it failed, is the engine
    /// refusing this account. Docker says it in English alone. On macOS it
    /// is another account's engine behind the shared socket, and opening
    /// one's own answers it: that reads as stopped.
    pub(crate) fn refused(said: &str) -> bool {
        let said = said.to_lowercase();
        !cfg!(target_os = "macos")
            && (said.contains("permission denied while trying to connect")
                || (said.contains("//./pipe/") && said.contains("access is denied")))
    }

    /// What lets this account use the engine behind `endpoint`.
    pub(crate) fn of(endpoint: &str) -> Allow {
        if cfg!(windows) {
            return Allow::Windows;
        }
        group_allows(endpoint)
    }

    /// What must be done, as the card's title.
    pub fn title(&self, name: &str) -> String {
        match self {
            Allow::LogIn => "Log out of this computer and back in.".to_owned(),
            _ => format!("Your account must be allowed to use {name}."),
        }
    }

    /// How it is done, under the title.
    pub fn line(&self, name: &str) -> String {
        match self {
            Allow::Join { .. } => {
                "Run this in a terminal, then log out of this computer and back in.".to_owned()
            }
            // a program systemd starts for the account keeps its old groups
            // while any other session of the account's is open
            Allow::LogIn => format!(
                "Your account can use {name} after that. If this shows again, restart the computer."
            ),
            Allow::Windows if name == DOCKER.name => format!(
                "If another account on this computer has {name} open, quit it there. Otherwise, ask an administrator of this computer to add your account to the docker-users group, then sign out of Windows and back in."
            ),
            Allow::Windows => format!(
                "If another account on this computer has {name} open, quit it there. Otherwise, ask an administrator of this computer."
            ),
            Allow::Ask => "Ask an administrator of this computer.".to_owned(),
        }
    }

    /// The command to run, where there is one.
    pub fn command(&self) -> Option<String> {
        match self {
            Allow::Join { group } => Some(format!("sudo usermod -aG {group} $USER")),
            _ => None,
        }
    }

    /// What a person agreeing to it should know first.
    pub fn note(&self) -> Option<String> {
        match self {
            Allow::Join { group } => Some(format!(
                "Accounts in the {group} group have an administrator's access to this computer."
            )),
            _ => None,
        }
    }

    /// The whole of it in words, for a message with no room for a card.
    pub fn sentence(&self, name: &str) -> String {
        let title = self.title(name);
        match self.command() {
            Some(c) => {
                format!("{title} Run {c} in a terminal, then log out of this computer and back in.")
            }
            None => format!("{title} {}", self.line(name)),
        }
    }
}

/// The group a socket is open to, and whether this account is in it: now
/// (then something else refuses it), from its next login, or not yet.
#[cfg(unix)]
fn group_allows(endpoint: &str) -> Allow {
    use std::os::unix::fs::MetadataExt as _;
    let socket = match endpoint.strip_prefix("unix://") {
        Some(s) => s,
        None if endpoint.is_empty() => "/var/run/docker.sock",
        None => return Allow::Ask,
    };
    let Ok(m) = std::fs::metadata(socket) else {
        return Allow::Ask;
    };
    // never root's own group, which no account is told to join
    if m.gid() == 0 || m.mode() & 0o060 != 0o060 {
        return Allow::Ask;
    }
    let gid = m.gid().to_string();
    let ask = |program: &str, args: &[&str]| {
        let mut c = Command::new(program);
        c.args(args);
        run_cmd(c, ASK).unwrap_or_default().trim().to_owned()
    };
    let has = |groups: &str| groups.split_whitespace().any(|g| g == gid);
    if has(&ask("id", &["-G"])) {
        return Allow::Ask;
    }
    let user = ask("id", &["-un"]);
    if !user.is_empty() && has(&ask("id", &["-G", &user])) {
        return Allow::LogIn;
    }
    let entry = ask("getent", &["group", &gid]);
    let group = entry.split(':').next().unwrap_or_default();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if group.is_empty() || !group.chars().all(plain) {
        return Allow::Ask;
    }
    Allow::Join {
        group: group.to_owned(),
    }
}

#[cfg(not(unix))]
fn group_allows(_: &str) -> Allow {
    Allow::Ask
}
