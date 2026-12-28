//! An extension's manifest (`extensions/<id>/extension.json`):
//! who it is, the program to run, and what it adds to the app (modes and
//! the commands that open them, run their verbs or their actions). Read
//! once at startup; the commands are registered from it before any
//! extension runs.

use cad_words::extension::manifest as words;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// The manifest's file name in an extension's folder.
pub const MANIFEST: &str = "extension.json";

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("{path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path}: {rule}")]
    Invalid { path: PathBuf, rule: ManifestRule },
}

/// A rule a manifest breaks, or a program it names
/// that is not there.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManifestRule {
    #[error("{}", cad_words::extension::manifest::id_value_must_be_lowercase_letters(.0))]
    Id(String),
    #[error("{}", cad_words::extension::manifest::protocol(.ours, .speaks))]
    Protocol { speaks: u32, ours: u32 },
    #[error("{}", cad_words::extension::manifest::PROGRAM_IS_EMPTY)]
    NoProgram,
    #[error("{}", cad_words::extension::manifest::value_was_not_found(.0))]
    NotFound(String),
    #[error("{}", cad_words::extension::manifest::mode_id_value_must_be_lowercase(.0))]
    ModeId(String),
    #[error("{}", cad_words::extension::manifest::mode_mode_reads_reads_only_part(.mode, .reads))]
    Reads { mode: String, reads: String },
    #[error("{}", cad_words::extension::manifest::command_command_must_start_with_id(.command, .id))]
    CommandPrefix { command: String, id: String },
    #[error("{}", cad_words::extension::manifest::command_command_must_be_id_verb(.command, .id))]
    CommandVerb { command: String, id: String },
    #[error("{}", cad_words::extension::manifest::command_value_needs_exactly_one_of(.0))]
    CommandWays(String),
    #[error("{}", cad_words::extension::manifest::command_command_opens_unknown_mode_mode(.command, .mode))]
    UnknownMode { command: String, mode: String },
}

impl ManifestRule {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Id(what) => {
                cad_words::extension::manifest::id_value_must_be_lowercase_letters(what)
            }
            Self::Protocol { speaks, ours } => {
                cad_words::extension::manifest::protocol(ours, speaks)
            }
            Self::NoProgram => cad_words::extension::manifest::PROGRAM_IS_EMPTY.into(),
            Self::NotFound(what) => cad_words::extension::manifest::value_was_not_found(what),
            Self::ModeId(what) => {
                cad_words::extension::manifest::mode_id_value_must_be_lowercase(what)
            }
            Self::Reads { mode, reads } => {
                cad_words::extension::manifest::mode_mode_reads_reads_only_part(mode, reads)
            }
            Self::CommandPrefix { command, id } => {
                cad_words::extension::manifest::command_command_must_start_with_id(command, id)
            }
            Self::CommandVerb { command, id } => {
                cad_words::extension::manifest::command_command_must_be_id_verb(command, id)
            }
            Self::CommandWays(what) => {
                cad_words::extension::manifest::command_value_needs_exactly_one_of(what)
            }
            Self::UnknownMode { command, mode } => {
                cad_words::extension::manifest::command_command_opens_unknown_mode_mode(
                    command, mode,
                )
            }
        }
    }
}

/// What the manifest says. `dir` is where it was found, not in the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Lowercase, the first part of every command id it declares.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// The extension protocol it speaks.
    pub protocol: u32,
    /// argv; see [`Manifest::command_line`].
    pub program: Vec<String>,
    /// What the program is and where to get it, for the card its tabs
    /// show when it is not on this computer ("Flow needs Python 3"); [`Manifest::missing_words`].
    #[serde(default)]
    pub needs: Option<Needs>,
    /// Places the user tells it in Settings (a program it drives): each
    /// a Browse… row on the extension's own Settings page, passed to it
    /// in its environment when it starts.
    #[serde(default)]
    pub settings: Vec<SettingDecl>,
    #[serde(default)]
    pub adds: Adds,
    #[serde(skip)]
    pub dir: PathBuf,
}

/// The program an extension runs on, in the user's words: its name
/// ("Python 3") and how to get it, a sentence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Needs {
    pub name: String,
    #[serde(default)]
    pub get: String,
}

/// A place the user can tell an extension in Settings: a program or an
/// app, picked with Browse…, given to the extension as `env` when it
/// starts; none picked, the variable is not set and the extension looks
/// where the program is usually installed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingDecl {
    /// Its key under the extension's settings (`settings.set
    /// {"key": "ext.<extension>.<id>"}`).
    pub id: String,
    /// The row's label ("Wind tunnel engine").
    pub label: String,
    /// The environment variable it is passed in.
    pub env: String,
    /// What it is and what empty means, the row's tooltip.
    #[serde(default)]
    pub tip: String,
}

/// What an extension adds: modes and their commands; new features in
/// existing modes and new options for existing tools will be more fields
/// here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Adds {
    #[serde(default)]
    pub modes: Vec<ModeSpec>,
    #[serde(default)]
    pub commands: Vec<CommandDecl>,
}

/// A mode: a tab of its own, opened from what it reads, one per part
/// (its tree holds as many things as the user makes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeSpec {
    pub id: String,
    /// What its tab is called ("Flow"), with the part's name.
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// What it reads: `part` (the only kind so far).
    #[serde(default = "part")]
    pub reads: String,
    /// Modes of an earlier version this one takes the place of: a part
    /// saved with their tabs opens this mode with them
    /// (`protocol::Replaced`).
    #[serde(default)]
    pub replaces: Vec<String>,
}

fn part() -> String {
    "part".into()
}

/// A command the extension adds to the registry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandDecl {
    /// `<extension id>.<verb>`.
    pub id: String,
    pub title: String,
    /// Opens a new tab of this mode on the active part.
    #[serde(default)]
    pub opens: Option<String>,
    /// Runs this action in the extension's active tab (`mode.action`).
    #[serde(default)]
    pub action: Option<String>,
    /// Runs one of the tree's verbs in the active tab, as its buttons and
    /// keys do (`Verb`), with `args`.
    #[serde(default)]
    pub verb: Option<Verb>,
    /// The action's or the verb's arguments (`{"kind": "flight"}`).
    #[serde(default)]
    pub args: serde_json::Value,
    #[serde(default)]
    pub icon: Option<String>,
    /// The short label under the icon in a command bar.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub keys: Vec<String>,
}

/// What the tree's buttons, keys and menus do; a manifest command can name one
/// with fixed arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verb {
    /// `mode.run` on the node selected.
    Run,
    /// `mode.stop` on the node selected.
    Stop,
    /// `mode.new {kind}`.
    New,
    /// `mode.add {kind}` to the node selected.
    Add,
    /// Type the selected node's new name.
    Rename,
    /// `mode.delete` the node selected.
    Delete,
}

impl Verb {
    /// The host's command for it (`extension.<verb>`).
    pub fn command(self) -> &'static str {
        match self {
            Verb::Run => "extension.run",
            Verb::Stop => "extension.stop",
            Verb::New => "extension.new",
            Verb::Add => "extension.add",
            Verb::Rename => "extension.rename",
            Verb::Delete => "extension.delete",
        }
    }
}

impl Manifest {
    /// Reads and checks `<dir>/extension.json`.
    pub fn load(dir: &Path) -> Result<Self, ManifestError> {
        let path = dir.join(MANIFEST);
        let text = std::fs::read_to_string(&path).map_err(|source| ManifestError::Read {
            path: path.clone(),
            source,
        })?;
        let mut m: Manifest =
            serde_json::from_str(&text).map_err(|source| ManifestError::Parse {
                path: path.clone(),
                source,
            })?;
        m.dir = dir.to_path_buf();
        m.check()
            .map_err(|rule| ManifestError::Invalid { path, rule })?;
        Ok(m)
    }

    /// The rules of a manifest, so a bad manifest is refused
    /// at discovery rather than half-working.
    pub fn check(&self) -> Result<(), ManifestRule> {
        let lower_word = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        };
        if !lower_word(&self.id) {
            return Err(ManifestRule::Id(self.id.clone()));
        }
        if self.protocol != crate::protocol::PROTOCOL_VERSION {
            return Err(ManifestRule::Protocol {
                speaks: self.protocol,
                ours: crate::protocol::PROTOCOL_VERSION,
            });
        }
        if self.program.is_empty() {
            return Err(ManifestRule::NoProgram);
        }
        for mode in &self.adds.modes {
            if !lower_word(&mode.id) {
                return Err(ManifestRule::ModeId(mode.id.clone()));
            }
            if mode.reads != "part" {
                return Err(ManifestRule::Reads {
                    mode: mode.id.clone(),
                    reads: mode.reads.clone(),
                });
            }
        }
        for c in &self.adds.commands {
            let Some(verb) = c.id.strip_prefix(&format!("{}.", self.id)) else {
                return Err(ManifestRule::CommandPrefix {
                    command: c.id.clone(),
                    id: self.id.clone(),
                });
            };
            if !lower_word(verb) {
                return Err(ManifestRule::CommandVerb {
                    command: c.id.clone(),
                    id: self.id.clone(),
                });
            }
            let ways = [c.opens.is_some(), c.action.is_some(), c.verb.is_some()];
            if ways.iter().filter(|w| **w).count() != 1 {
                return Err(ManifestRule::CommandWays(c.id.clone()));
            }
            if let Some(mode) = &c.opens
                && self.mode(mode).is_none()
            {
                return Err(ManifestRule::UnknownMode {
                    command: c.id.clone(),
                    mode: mode.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn mode(&self, id: &str) -> Option<&ModeSpec> {
        self.adds.modes.iter().find(|m| m.id == id)
    }

    /// The mode that is `id`, or that replaces it (a part saved by an
    /// earlier version).
    pub fn mode_for(&self, id: &str) -> Option<&ModeSpec> {
        self.mode(id).or_else(|| {
            self.adds
                .modes
                .iter()
                .find(|m| m.replaces.iter().any(|r| r == id))
        })
    }

    /// What its tabs' card says when its program is not on this
    /// computer: the manifest's `needs` ("Flow needs Python 3. Get it
    /// …"), else the program's own name.
    pub fn missing_words(&self, program: &str) -> cad_words::Text {
        match &self.needs {
            Some(n) if n.get.is_empty() => words::name_needs_name2(&self.name, &n.name),
            Some(n) => words::name_needs_name2_get(&n.get, &self.name, &n.name),
            None => words::name_needs_program_which_is_not(&self.name, program),
        }
    }

    /// The command declared for an action without arguments, if any.
    pub fn command_for_action(&self, action: &str) -> Option<&CommandDecl> {
        self.adds
            .commands
            .iter()
            .find(|c| c.action.as_deref() == Some(action) && c.args.is_null())
    }

    /// The program and its arguments, resolved: a bare name is looked up
    /// on `PATH` and in the usual places (an app started from the Finder
    /// has only `/usr/bin:/bin:/usr/sbin:/sbin`), never one of macOS'
    /// stand-ins for a tool not installed; a relative path is the
    /// extension folder's.
    pub fn command_line(&self) -> Result<(PathBuf, Vec<String>), ManifestRule> {
        let (first, rest) = self.program.split_first().ok_or(ManifestRule::NoProgram)?;
        let program = if first.contains('/') || (cfg!(windows) && first.contains('\\')) {
            let p = Path::new(first);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                self.dir.join(p)
            }
        } else {
            find_program(first).ok_or_else(|| ManifestRule::NotFound(first.clone()))?
        };
        Ok((program, rest.to_vec()))
    }
}

/// `name` on `PATH`, then in the places tools are installed on macOS and
/// Linux; never one of macOS' stand-ins for a developer tool that is not
/// installed ([`stand_in_without_tool`]). On Windows by its executable's
/// names too ([`program_names`]: `python3.exe`, `python.exe`), the Store's
/// aliases (`WindowsApps`) last: there `python3.exe` may be a stand-in that
/// opens the Store when no Python is installed from it.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(not(windows)) {
        for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            dirs.push(PathBuf::from(d));
        }
    }
    let store = |d: &PathBuf| {
        cfg!(windows)
            && d.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
    };
    let (aliases, dirs): (Vec<PathBuf>, Vec<PathBuf>) = dirs.into_iter().partition(store);
    let developer = developer_dirs();
    let names = program_names(name);
    dirs.iter().chain(&aliases).find_map(|d| {
        names
            .iter()
            .map(|n| d.join(n))
            .find(|p| p.is_file() && !stand_in_without_tool(p, &developer))
    })
}

/// The file names a program called `name` may have: `name` itself, and on
/// Windows an executable's (`name.exe`, `.cmd`, `.bat` where `name` has no
/// extension), `python3` there also as `python`, which a Windows Python
/// installs as `python.exe`.
pub fn program_names(name: &str) -> Vec<String> {
    if cfg!(not(windows)) {
        return vec![name.to_owned()];
    }
    let mut stems = vec![name.to_owned()];
    if name.eq_ignore_ascii_case("python3") {
        stems.push("python".to_owned());
    }
    let mut out = Vec::new();
    for stem in stems {
        if Path::new(&stem).extension().is_some() {
            out.push(stem);
        } else {
            for ext in [".exe", ".cmd", ".bat"] {
                out.push(format!("{stem}{ext}"));
            }
        }
    }
    out
}

/// Whether `path` is one of macOS' stand-ins in `/usr/bin` for a
/// developer tool (`python3`, `git`: small programs that link
/// `libxcselect`) whose tool is in none of the `developer` folders. Run
/// on a Mac without the Command Line Tools, `/usr/bin/python3` asks to
/// install them and exits: an extension on it never starts, and the user
/// sees a dialog about developer tools instead of what it needs. With them (or Xcode) it runs the real one.
pub fn stand_in_without_tool(path: &Path, developer: &[PathBuf]) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let stand_in = std::fs::read(path).is_ok_and(|bytes| {
        bytes
            .windows(b"libxcselect".len())
            .any(|w| w == b"libxcselect")
    });
    stand_in
        && !developer
            .iter()
            .any(|d| d.join("usr").join("bin").join(name).is_file())
}

/// Where macOS' stand-ins find their tools: the folder `xcode-select`
/// chose (or `DEVELOPER_DIR`), else the Command Line Tools' or Xcode's.
/// None elsewhere than macOS, which has no stand-ins.
fn developer_dirs() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let mut out: Vec<PathBuf> = std::env::var_os("DEVELOPER_DIR")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Ok(p) = std::fs::read_link("/var/db/xcode_select_link") {
        out.push(p);
    }
    out.push(PathBuf::from("/Library/Developer/CommandLineTools"));
    out.push(PathBuf::from("/Applications/Xcode.app/Contents/Developer"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program's file names: itself on macOS and Linux; on Windows an
    /// executable's, `python3` as `python` too, a name with its extension
    /// as it is.
    #[test]
    fn a_program_is_looked_for_by_its_executables_names() {
        if cfg!(windows) {
            assert_eq!(
                program_names("python3"),
                [
                    "python3.exe",
                    "python3.cmd",
                    "python3.bat",
                    "python.exe",
                    "python.cmd",
                    "python.bat"
                ]
            );
            assert_eq!(program_names("tool.exe"), ["tool.exe"]);
        } else {
            assert_eq!(program_names("python3"), ["python3"]);
        }
    }

    fn flow() -> Manifest {
        serde_json::from_str(
            r#"{
              "id": "flow", "name": "Flow", "protocol": 2,
              "program": ["python3", "-I", "main.py"],
              "adds": {
                "modes": [{"id": "flow", "title": "Flow", "icon": "flow", "replaces": ["study"]}],
                "commands": [
                  {"id": "flow.open", "title": "Flow Simulations", "opens": "flow"},
                  {"id": "flow.show_pressure", "title": "Show Pressure", "action": "pressure"},
                  {"id": "flow.new_flight", "title": "New Flight Simulation", "verb": "new",
                   "args": {"kind": "flight"}}
                ]
              }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn a_good_manifest_checks() {
        let m = flow();
        assert_eq!(m.check(), Ok(()));
        assert_eq!(m.mode("flow").unwrap().reads, "part");
        // a part saved with an earlier version's tabs opens this mode
        assert!(m.mode("study").is_none());
        assert_eq!(m.mode_for("study").unwrap().id, "flow");
        assert_eq!(m.mode_for("flow").unwrap().id, "flow");
        assert!(m.mode_for("other").is_none());
        assert_eq!(
            m.command_for_action("pressure").unwrap().id,
            "flow.show_pressure"
        );
        assert!(m.command_for_action("stop").is_none());
        let new = &m.adds.commands[2];
        assert_eq!(new.verb, Some(Verb::New));
        assert_eq!(new.verb.unwrap().command(), "extension.new");
        assert_eq!(new.args["kind"], "flight");
    }

    #[test]
    fn bad_manifests_are_refused_with_a_reason() {
        let mut m = flow();
        m.adds.commands[1].id = "other.run".into();
        assert!(
            m.check()
                .unwrap_err()
                .to_string()
                .contains("must start with `flow.`")
        );
        let mut m = flow();
        m.adds.commands[0].opens = Some("nope".into());
        assert!(m.check().unwrap_err().to_string().contains("unknown mode"));
        let mut m = flow();
        m.adds.commands[1].opens = Some("flow".into());
        assert!(m.check().unwrap_err().to_string().contains("exactly one"));
        let mut m = flow();
        m.adds.commands[2].action = Some("new".into());
        assert!(m.check().unwrap_err().to_string().contains("exactly one"));
        let mut m = flow();
        m.protocol = 9;
        assert!(m.check().unwrap_err().to_string().contains("protocol 9"));
        let mut m = flow();
        m.id = "Flow".into();
        assert!(m.check().is_err());
        let mut m = flow();
        m.adds.modes[0].reads = "assembly".into();
        assert!(m.check().unwrap_err().to_string().contains("only `part`"));
    }

    /// MacOS' `/usr/bin/python3` without the Command Line
    /// Tools asks to install them and exits: it is not the program, and
    /// the card names what is missing instead.
    #[test]
    fn a_stand_in_for_a_tool_not_installed_is_not_the_program() {
        let dir = std::env::temp_dir().join(format!("cad-stand-in-{}", std::process::id()));
        let bin = dir.join("bin");
        let tools = dir.join("tools");
        std::fs::create_dir_all(&bin).unwrap();
        let stand_in = bin.join("python3");
        std::fs::write(
            &stand_in,
            b"\xcf\xfa\xed\xfe .. /usr/lib/libxcselect.dylib ..",
        )
        .unwrap();
        let real = bin.join("tool");
        std::fs::write(&real, b"\xcf\xfa\xed\xfe .. /usr/lib/libSystem.B.dylib ..").unwrap();
        assert!(stand_in_without_tool(&stand_in, &[]), "no tools at all");
        assert!(stand_in_without_tool(
            &stand_in,
            std::slice::from_ref(&tools)
        ));
        assert!(!stand_in_without_tool(&real, &[]), "a program of its own");
        // the Command Line Tools installed: it runs theirs
        std::fs::create_dir_all(tools.join("usr/bin")).unwrap();
        std::fs::write(tools.join("usr/bin/python3"), b"").unwrap();
        assert!(!stand_in_without_tool(
            &stand_in,
            std::slice::from_ref(&tools)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A program not on this computer: the card says what
    /// is needed and where to get it.
    #[test]
    fn what_is_missing_in_words() {
        let mut m = flow();
        assert_eq!(
            m.missing_words("python3").english(),
            "Flow needs python3, which is not on this computer. Install it, then click Start Again."
        );
        m.needs = Some(Needs {
            name: "Python 3".into(),
            get: "Get it free from python.org.".into(),
        });
        assert_eq!(
            m.missing_words("python3").english(),
            "Flow needs Python 3. Get it free from python.org."
        );
    }

    #[test]
    fn relative_programs_are_the_extension_folders() {
        let mut m = flow();
        m.dir = PathBuf::from("/x/flow");
        m.program = vec!["bin/run".into(), "--fast".into()];
        let (p, args) = m.command_line().unwrap();
        assert_eq!(p, PathBuf::from("/x/flow/bin/run"));
        assert_eq!(args, vec!["--fast".to_owned()]);
        m.program = vec!["surely-no-such-program-here".into()];
        assert!(
            m.command_line()
                .unwrap_err()
                .to_string()
                .contains("not found")
        );
    }
}
