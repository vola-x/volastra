//! Where this computer keeps its PDM token (a device's token, shown once): the
//! system's keychain on a Mac, through its
//! `security` tool; elsewhere a file only its user may read, beside
//! Settings. Never in Settings itself, which people send to each other.
//! Under the harness and in tests, a keychain in memory: the app goes the
//! same way (each call on the PDM worker, its answer applied later)
//! and the user's keychain is never touched. No GPUI.

use cad_brand::{app, pdm};
use cad_words::ui::pdm_keychain as words;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Where tokens are kept.
#[derive(Clone, Debug)]
pub enum Keychain {
    /// The system's (the Mac's keychain; a private file elsewhere).
    System,
    /// This process's alone, gone when it ends: the harness's and tests'.
    Memory(Arc<Mutex<HashMap<String, String>>>),
}

impl Default for Keychain {
    fn default() -> Self {
        Keychain::Memory(Arc::default())
    }
}

impl Keychain {
    /// The token kept for `server`, if any.
    pub fn load(&self, server: &str) -> Option<String> {
        self.read(server).ok().flatten()
    }

    /// [`Keychain::load`], saying why when the keychain did not answer
    /// (locked, or access refused) rather than taking it for none kept.
    pub fn read(&self, server: &str) -> Result<Option<String>, cad_words::Text> {
        match self {
            Keychain::System => read(server),
            Keychain::Memory(m) => Ok(m
                .lock()
                .map_err(|_| words::THE_KEYCHAIN_IS_NOT_THERE)?
                .get(server)
                .cloned()),
        }
    }

    /// Keeps `token` for `server`, replacing one kept before.
    pub fn save(&self, server: &str, token: &str) -> Result<(), cad_words::Text> {
        match self {
            Keychain::System => save(server, token),
            Keychain::Memory(m) => {
                m.lock()
                    .map_err(|_| words::THE_KEYCHAIN_IS_NOT_THERE)?
                    .insert(server.to_owned(), token.to_owned());
                Ok(())
            }
        }
    }

    /// Forgets the token kept for `server`.
    pub fn forget(&self, server: &str) {
        match self {
            Keychain::System => forget(server),
            Keychain::Memory(m) => {
                if let Ok(mut m) = m.lock() {
                    m.remove(server);
                }
            }
        }
    }
}

/// The keychain item's service, from the products' names (a rename signs
/// everyone out); its account is the server's address.
const SERVICE: &str = concat!(app!(), " ", pdm!());

fn read(server: &str) -> Result<Option<String>, cad_words::Text> {
    if cfg!(target_os = "macos") {
        let out = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", SERVICE, "-a", server, "-w"])
            .output()
            .map_err(|e| words::the_keychain_could_not_be_asked(&e))?;
        if !out.status.success() {
            // 44 is "not found": none kept; anything else is the keychain
            // refusing (locked, access denied), which is not the same
            if out.status.code() == Some(44) {
                return Ok(None);
            }
            let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            log::warn!("the keychain did not give the sign-in: {said}");
            return Err(if said.is_empty() {
                words::THE_KEYCHAIN_REFUSED.into()
            } else {
                // the system's own words, as the keychain gave them
                cad_words::Text::verbatim(said.trim_start_matches("security: ").to_owned())
            });
        }
        let token = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        return Ok((!token.is_empty()).then_some(token));
    }
    let Some(path) = file() else {
        return Ok(None);
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(None);
    };
    Ok(text.lines().find_map(|l| {
        let (s, t) = l.split_once('\t')?;
        (s == server).then(|| t.to_owned())
    }))
}

fn save(server: &str, token: &str) -> Result<(), cad_words::Text> {
    if cfg!(target_os = "macos") {
        // the token goes to `security` on its input, never in its
        // arguments, which anyone on this computer can read (`ps`)
        use std::io::Write as _;
        let quote = |t: &str| format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""));
        // the label is what Keychain Access and the system's prompts show
        // (the service else): the product's name
        let line = format!(
            "add-generic-password -U -s {} -a {} -l {} -w {}\n",
            quote(SERVICE),
            quote(server),
            quote(cad_brand::PDM),
            quote(token)
        );
        let mut child = std::process::Command::new("/usr/bin/security")
            .arg("-i")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        if let Some(mut input) = child.stdin.take() {
            input
                .write_all(line.as_bytes())
                .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        return if out.status.success() && out.stderr.is_empty() {
            Ok(())
        } else {
            Err(words::THE_KEYCHAIN_DID_NOT_TAKE_THE.into())
        };
    }
    let path = file().ok_or(cad_words::Text::from(
        words::NO_FOLDER_FOR_VOLASTRAS_SETTINGS,
    ))?;
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with(&format!("{server}\t")))
        .map(str::to_owned)
        .collect();
    lines.push(format!("{server}\t{token}"));
    write_private(&path, &lines.join("\n")).map_err(|e| cad_words::Text::verbatim(e.to_string()))
}

fn forget(server: &str) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("/usr/bin/security")
            .args(["delete-generic-password", "-s", SERVICE, "-a", server])
            .output();
        return;
    }
    if let Some(path) = file() {
        let lines: Vec<String> = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.starts_with(&format!("{server}\t")))
            .map(str::to_owned)
            .collect();
        let _ = write_private(&path, &lines.join("\n"));
    }
}

fn file() -> Option<PathBuf> {
    crate::settings::support_dir().map(|d| d.join(concat!(cad_brand::pdm_id!(), "-tokens")))
}

/// Writes `text` to a file only its user may read, from its making on
/// (never readable by others for a moment before a chmod).
fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())?;
    #[cfg(unix)]
    {
        // one made before, perhaps looser
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
