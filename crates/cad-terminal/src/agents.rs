//! The AI agents a terminal can start: which there are, which are on this
//! computer, and how each is started with the app's skill.

use crate::session::login_shell;
use std::path::{Path, PathBuf};

/// How an agent is told of the app's skill, with nothing sent to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skill {
    /// A folder holding a plugin, loaded for this run.
    Plugin(&'static str),
    /// A file of instructions, named in a variable that holds its settings
    /// as JSON (`{"instructions": [...]}`).
    Instructions(&'static str),
}

/// An agent there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agent {
    /// Its command, and what a script names it by.
    pub id: &'static str,
    pub name: &'static str,
    /// What its command is given besides.
    args: &'static str,
    /// What names a session to go on with; none where it says of none.
    resume: Option<&'static str>,
    skill: Skill,
}

/// The agents known of, in the order offered.
pub const AGENTS: &[Agent] = &[
    Agent {
        id: "claude",
        name: "Claude Code",
        args: "",
        resume: Some("--resume"),
        skill: Skill::Plugin("--plugin-dir"),
    },
    Agent {
        id: "opencode",
        name: "opencode",
        // the service it keeps running reads no terminal's variables
        args: " --standalone",
        resume: None,
        skill: Skill::Instructions("OPENCODE_CONFIG_CONTENT"),
    },
];

impl Agent {
    pub fn of(id: &str) -> Option<&'static Agent> {
        AGENTS.iter().find(|a| a.id == id)
    }

    /// What is run to start it, the skill in the plugin folder `plugin`,
    /// or to go on with a session of its.
    pub fn command(&self, plugin: &Path, session: Option<&str>) -> String {
        let mut command = format!("{}{}", self.id, self.args);
        if let Skill::Plugin(flag) = self.skill {
            command += &format!(" {flag} {}", quoted(&plugin.to_string_lossy()));
        }
        if let (Some(flag), Some(id)) = (self.resume, session) {
            command += &format!(" {flag} {}", quoted(id));
        }
        command
    }

    /// The variables it starts with: the skill's file is `skill`.
    pub fn env(&self, skill: &Path) -> Vec<(String, String)> {
        match self.skill {
            Skill::Plugin(_) => vec![],
            Skill::Instructions(var) => {
                let path = skill
                    .to_string_lossy()
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"");
                vec![(var.to_owned(), format!("{{\"instructions\":[\"{path}\"]}}"))]
            }
        }
    }
}

/// A text as one word of a shell's.
#[cfg(not(windows))]
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A text as one word of PowerShell's: in single quotes, which PowerShell
/// expands nothing in, a quote in it doubled.
#[cfg(windows)]
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The shell and its arguments that run `command` in the user's own shell,
/// as a terminal has it, then stay.
#[cfg(not(windows))]
pub fn run_then_stay(command: &str) -> (String, Vec<String>) {
    let shell = login_shell();
    let then = format!("{command}; exec {} -l", quoted(&shell));
    (shell, vec!["-l".into(), "-i".into(), "-c".into(), then])
}

/// PowerShell stays once the command ends (`-NoExit`).
#[cfg(windows)]
pub fn run_then_stay(command: &str) -> (String, Vec<String>) {
    let args = ["-NoLogo", "-NoExit", "-Command", command];
    (login_shell(), args.map(str::to_owned).to_vec())
}

/// The agents on this computer: on Windows those on the PATH, which a
/// windowed app has as the user's shells do.
#[cfg(windows)]
pub fn found() -> Vec<&'static Agent> {
    AGENTS
        .iter()
        .filter(|a| crate::windows::on_path(a.id).is_some())
        .collect()
}

/// The agents on this computer: those the user's own shell finds, which
/// sets its PATH as a windowed app's has none of it. Slow (it starts a
/// shell): off the window's thread.
#[cfg(not(windows))]
pub fn found() -> Vec<&'static Agent> {
    let shell = login_shell();
    let ask: Vec<String> = AGENTS
        .iter()
        .map(|a| format!("command -v {} >/dev/null 2>&1 && echo found:{}", a.id, a.id))
        .collect();
    let asked = std::process::Command::new(&shell)
        .args(["-l", "-i", "-c", &format!("{}; true", ask.join("; "))])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let said = match asked {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(e) => {
            log::warn!("terminal: {shell} did not answer which agents there are: {e}");
            String::new()
        }
    };
    AGENTS
        .iter()
        .filter(|a| {
            said.lines()
                .any(|l| l.trim().ends_with(&format!("found:{}", a.id)))
        })
        .collect()
}

/// A folder of the PATH the user's shells have, with the app's command line
/// in it before the rest.
pub fn path_with(bin: &Path) -> String {
    let own = std::env::var("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = vec![bin.to_owned()];
    dirs.extend(std::env::split_paths(&own).filter(|d| d != bin));
    std::env::join_paths(dirs)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or(own)
}
