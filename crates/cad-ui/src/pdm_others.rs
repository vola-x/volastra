//! Other Cads on this computer holding the PDM's files (the lock on its
//! cache): found by the lock itself, since one may have no window to quit
//! from (a script's, a test's, one left hung), and quit from this one
//! ("users should not be asked to open activity manager"). Only a process
//! whose program is the app is stopped: asked to quit first (SIGTERM), made
//! to only if it has not within a few seconds. Unix only; elsewhere there is
//! nothing to offer. No GPUI.

use crate::app_state::AppState;
use crate::pdm_state::Link;
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_others as words;
use futures::FutureExt as _;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the Cads asked to quit are waited for before the dialog
/// says which are still open (most likely asking to save).
#[cfg_attr(not(unix), allow(dead_code))] // asked by TERM: macOS and Linux
const ASKED: Duration = Duration::from_secs(6);

/// The other processes holding `lock` open, as `lsof` says, each with its
/// program.
fn holding(lock: &Path) -> Vec<(u32, Option<PathBuf>)> {
    let lsof = ["/usr/sbin/lsof", "/usr/bin/lsof", "lsof"]
        .into_iter()
        .find(|p| !p.starts_with('/') || Path::new(p).exists())
        .unwrap_or("lsof");
    let Ok(out) = std::process::Command::new(lsof)
        .arg("-t")
        .arg("--")
        .arg(lock)
        .output()
    else {
        return Vec::new();
    };
    let me = std::process::id();
    let mut held: Vec<(u32, Option<PathBuf>)> = Vec::new();
    for pid in String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
    {
        let exe = program(pid);
        // Imbrex Link's program holds the lock for the app that started it: said as that app, or left out when it is
        // this one's (an old link still finishing its last request)
        let (pid, exe) = match exe
            .as_deref()
            .is_some_and(is_link)
            .then(|| parent(pid))
            .flatten()
        {
            Some(app) if app == me => continue,
            Some(app) if program(app).as_deref().is_some_and(is_cad) => (app, program(app)),
            _ => (pid, exe),
        };
        if pid != me && !held.iter().any(|(p, _)| *p == pid) {
            held.push((pid, exe));
        }
    }
    held
}

/// Who holds the cache, as a person would name it: Imbrex Link's program
/// said as the app that started it; none when that is this app (its link
/// from before, still finishing).
pub(crate) fn holder_as_app(
    h: Option<crate::pdm_link::cache::Holder>,
) -> Option<crate::pdm_link::cache::Holder> {
    let h = h?;
    if !is_link(Path::new(&h.exe)) {
        return Some(h);
    }
    match parent(h.pid) {
        Some(app) if app == std::process::id() => None,
        Some(app) => Some(crate::pdm_link::cache::Holder {
            pid: app,
            exe: program(app)
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        }),
        None => Some(h),
    }
}

/// Whether `exe` is Imbrex Link's program.
pub(crate) fn is_link(exe: &Path) -> bool {
    let link = crate::pdm_link::builds::program();
    let stem = Path::new(&link).file_stem().map(|s| s.to_owned());
    exe.file_stem().is_some_and(|n| Some(n.to_owned()) == stem)
}

/// The process that started `pid`, as `ps` says.
fn parent(pid: u32) -> Option<u32> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .ok()
        .filter(|p| *p > 1)
}

/// The program process `pid` runs, as the system says (not as it was
/// started: a relative path, a link).
#[cfg(target_os = "macos")]
pub(crate) fn program(pid: u32) -> Option<PathBuf> {
    let mut buf = vec![0u8; 4096];
    // SAFETY: the buffer is as long as said; proc_pidpath writes at most
    // that many bytes and answers how many, or 0 on failure
    let n = unsafe {
        libc::proc_pidpath(
            pid as libc::c_int,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    (n > 0).then(|| {
        buf.truncate(n as usize);
        PathBuf::from(String::from_utf8_lossy(&buf).into_owned())
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn program(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(not(unix))]
pub(crate) fn program(_: u32) -> Option<PathBuf> {
    None
}

/// Whether `exe` is an app: its program's name, a release's or
/// cargo's (`cad_brand::APP_PROGRAMS`).
pub fn is_cad(exe: &Path) -> bool {
    exe.file_stem()
        .filter(|_| {
            exe.extension()
                .is_none_or(|x| x.eq_ignore_ascii_case("exe"))
        })
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            cad_brand::APP_PROGRAMS
                .iter()
                .any(|p| n.eq_ignore_ascii_case(p))
        })
}

/// Whether process `pid` is still there.
#[cfg(unix)]
pub(crate) fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists; kill has no
    // memory preconditions
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Quit Other Cads, asked first: who holds the
/// files is looked up, said with what each had unsaved at its last
/// autosave, and only then are they asked to quit as their own Quit would
/// (SIGTERM, which an app takes as Quit: its Save Changes question in
/// its own window). One still open after that is most likely asking it:
/// Force Quit is offered then, saying what is lost, never on its own.
#[derive(Clone, Debug, PartialEq)]
pub enum QuitOthers {
    /// Who holds the files is being looked up.
    Looking,
    /// Found: Cancel, or Ask Them to Quit.
    Ask(Vec<Other>),
    /// Asked to quit; waiting for them to go.
    Asking(Vec<Other>),
    /// Asked, and still open: Ask Again, Force Quit or Cancel.
    Still(Vec<Other>),
}

/// Another process holding the PDM's files.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub pid: u32,
    /// Its program, when the system says.
    pub exe: Option<PathBuf>,
    /// Whether it is an app: only those are asked to quit.
    pub cad: bool,
    /// The documents it had unsaved at its last autosave (its session's
    /// manifest under the recovery folder): work changed since is not
    /// known here, so this is a floor, not the whole.
    pub unsaved: Vec<String>,
}

impl Other {
    /// As the dialog names it.
    pub fn name(&self) -> String {
        match &self.exe {
            Some(e) => {
                words::home_relative_process_pid(&(crate::file_views::home_relative(e)), &self.pid)
                    .to_string()
            }
            None => words::a_program_process_pid(&self.pid).to_string(),
        }
    }
}

/// Who holds the lock at `lock`, each with what it had unsaved at its
/// last autosave under `recovery`.
fn look(lock: &Path, recovery: Option<&Path>) -> Vec<Other> {
    holding(lock)
        .into_iter()
        .map(|(pid, exe)| {
            // an Imbrex Link whose app is gone holds nothing unsaved and
            // is asked to quit as an app is
            let link = exe.as_deref().is_some_and(is_link);
            let cad = link || exe.as_deref().is_some_and(is_cad);
            Other {
                pid,
                unsaved: match (cad && !link, recovery) {
                    (true, Some(r)) => crate::recovery::autosaved_by(r, pid),
                    _ => Vec::new(),
                },
                exe,
                cad,
            }
        })
        .collect()
}

/// Asks each app among `others` to quit (SIGTERM: its Quit), waits
/// up to [`ASKED`] for them; those still running.
#[cfg(unix)]
fn ask_to_quit(others: Vec<Other>) -> Vec<Other> {
    let asked: Vec<Other> = others.into_iter().filter(|o| o.cad).collect();
    for o in &asked {
        // SAFETY: as `alive`
        unsafe { libc::kill(o.pid as libc::pid_t, libc::SIGTERM) };
    }
    let until = std::time::Instant::now() + ASKED;
    while asked.iter().any(|o| alive(o.pid)) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    asked.into_iter().filter(|o| alive(o.pid)).collect()
}

/// Makes each of `others` quit (SIGKILL): what it had not saved is lost.
/// Those still running.
#[cfg(unix)]
fn force_quit(others: Vec<Other>) -> Vec<Other> {
    for o in others.iter().filter(|o| o.cad) {
        // SAFETY: as `alive`
        unsafe { libc::kill(o.pid as libc::pid_t, libc::SIGKILL) };
    }
    std::thread::sleep(Duration::from_millis(300));
    others.into_iter().filter(|o| alive(o.pid)).collect()
}

#[cfg(not(unix))]
fn ask_to_quit(others: Vec<Other>) -> Vec<Other> {
    others
}

#[cfg(not(unix))]
fn force_quit(others: Vec<Other>) -> Vec<Other> {
    others
}

impl AppState {
    /// `pdm.quit_others`: `{}` looks up who holds this computer's
    /// PDM files and asks the user (the dialog); `{"go": true}` asks
    /// them to quit as their own Quit would; `{"force": true}` makes those
    /// still open quit; `{"cancel": true}` closes the dialog. Lookups and
    /// waits run off the UI thread; once none is left this one connects.
    pub(crate) fn pdm_quit_others(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if flag("cancel") {
            self.pdm.quit_others = None;
            return Ok(());
        }
        let Link::Busy { dir, .. } = &self.pdm.link else {
            self.pdm.quit_others = None;
            return Err(words::NO_OTHER_VOLASTRA_IS_USING_IMBREX.into());
        };
        if !cfg!(unix) {
            return Err(words::QUITTING_OTHER_VOLASTRAS_IS_BUILT_FOR.into());
        }
        let lock = crate::pdm_link::cache::lock_path(dir);
        let recovery = self.files.recovery.root.clone();
        let debug = self.pdm.debug_others.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let found = |others: Vec<Other>| -> Apply {
            Box::new(move |s: &mut AppState| {
                if others.is_empty() {
                    s.pdm.quit_others = None;
                    s.say_status(words::NO_OTHER_VOLASTRA_HOLDS_IMBREXS_FILES, false);
                    s.pdm.connect_again = None;
                    s.pdm_connect();
                } else {
                    s.pdm.quit_others = Some(QuitOthers::Ask(others));
                }
            })
        };
        match (flag("go"), flag("force"), self.pdm.quit_others.clone()) {
            // asked: those found are asked to quit
            (true, _, Some(QuitOthers::Ask(o) | QuitOthers::Still(o))) => {
                self.pdm.quit_others = Some(QuitOthers::Asking(o.clone()));
                w.spawn_any(move |_| {
                    async move {
                        let left = match debug {
                            // a script's stand-ins are never signalled
                            Some(_) => Vec::new(),
                            None => tokio::task::spawn_blocking(move || ask_to_quit(o))
                                .await
                                .unwrap_or_default(),
                        };
                        Box::new(move |s: &mut AppState| s.pdm_others_left(left, false)) as Apply
                    }
                    .boxed()
                });
            }
            (_, true, Some(QuitOthers::Still(o))) => {
                self.pdm.quit_others = Some(QuitOthers::Asking(o.clone()));
                w.spawn_any(move |_| {
                    async move {
                        let left = match debug {
                            Some(_) => Vec::new(),
                            None => tokio::task::spawn_blocking(move || force_quit(o))
                                .await
                                .unwrap_or_default(),
                        };
                        Box::new(move |s: &mut AppState| s.pdm_others_left(left, true)) as Apply
                    }
                    .boxed()
                });
            }
            // under way: nothing more
            (_, _, Some(QuitOthers::Looking | QuitOthers::Asking(_))) => {}
            (true, _, _) | (_, true, _) => {
                return Err(words::QUIT_OTHER_VOLASTRAS_ASKS_FIRST_OPEN.into());
            }
            // asked again: looked up again
            (false, false, _) => {
                self.pdm.quit_others = Some(QuitOthers::Looking);
                w.spawn_any(move |_| {
                    async move {
                        let others = match debug {
                            Some(d) => d,
                            None => tokio::task::spawn_blocking(move || {
                                look(&lock, recovery.as_deref())
                            })
                            .await
                            .unwrap_or_default(),
                        };
                        found(others)
                    }
                    .boxed()
                });
            }
        }
        Ok(())
    }

    /// The others asked (or made) to quit and `left` still there: done
    /// and connecting when none is, else the dialog says who.
    fn pdm_others_left(&mut self, left: Vec<Other>, forced: bool) {
        if !matches!(self.pdm.quit_others, Some(QuitOthers::Asking(_))) {
            return;
        }
        if left.is_empty() {
            self.pdm.quit_others = None;
            self.say_status(
                if forced {
                    words::THE_OTHER_VOLASTRAS_WERE_MADE_TO
                } else {
                    words::THE_OTHER_VOLASTRAS_QUIT_CONNECTING
                },
                false,
            );
            self.pdm.connect_again = None;
            self.pdm_connect();
        } else {
            self.pdm.quit_others = Some(QuitOthers::Still(left));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cad_is_taken_for_cad() {
        assert!(is_cad(Path::new(
            "/Applications/Cad.app/Contents/MacOS/cad"
        )));
        assert!(is_cad(Path::new("/home/ada/src/cad/target/debug/cad")));
        // a release's bundle names its program after the app
        assert!(is_cad(Path::new(&format!(
            "/Applications/{0}.app/Contents/MacOS/{0}",
            cad_brand::APP
        ))));
        assert!(is_cad(Path::new(r"C:\Apps\cad.exe")) || !cfg!(windows));
        assert!(!is_cad(Path::new("/usr/bin/vim")));
        assert!(!is_cad(Path::new("/opt/cad/bin/cad-helper")));
        assert!(!is_cad(Path::new("/opt/cad/bin/cad.sh")));
    }

    #[cfg(unix)]
    #[test]
    fn the_others_holding_a_lock_are_found_and_this_process_is_not_among_them() {
        let dir = std::env::temp_dir().join(format!("cad-others-{}", std::process::id()));
        let store = pdm_protocol::StoreId::new();
        let held = pdm_client::cache::Cache::open(&dir, store).unwrap();
        let lock = pdm_client::cache::Cache::lock_path(dir.join(store.0.to_string()));
        assert!(lock.exists());
        // this process holds it, and is never one to quit
        assert!(holding(&lock).is_empty());
        assert!(look(&lock, None).is_empty());
        drop(held);
        // another process holding it is found; one that is not the app is
        // left alone and named
        let mut other = std::process::Command::new("python3")
            .arg("-c")
            .arg("import fcntl,sys,time; f=open(sys.argv[1],'a'); fcntl.flock(f, fcntl.LOCK_EX); print('held', flush=True); time.sleep(30)")
            .arg(&lock)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        use std::io::BufRead as _;
        std::io::BufReader::new(other.stdout.take().unwrap())
            .read_line(&mut said)
            .unwrap();
        assert_eq!(said.trim(), "held");
        let found = holding(&lock);
        assert!(found.iter().any(|(pid, _)| *pid == other.id()), "{found:?}");
        let others = look(&lock, None);
        let o = others.iter().find(|o| o.pid == other.id()).unwrap();
        assert!(!o.cad && o.unsaved.is_empty());
        assert!(o.name().contains(&format!("process {}", other.id())));
        // asked to quit: only Cads are, so nothing is
        assert!(ask_to_quit(others).is_empty());
        assert!(alive(other.id()), "not the app: left running");
        let _ = other.kill();
        let _ = other.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
