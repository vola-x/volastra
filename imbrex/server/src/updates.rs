//! Updates of this server (`pdm_protocol::updates`): an Admin's ask, left for
//! the updater beside it, and how it goes, told to every connection.
//!
//! The updater (`updater.sh`, run by the machine, not in this container) and
//! the server share a folder each way: the server leaves a version's name in
//! `asked/request`, which the updater checks for itself, and reads
//! `said/state.json`, which it cannot write. So whoever takes over the server
//! can have it run another published version, and nothing else on the machine.

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use axum::Json;
use axum::extract::State;
use cad_brand::{APP, PDM, PDM_ID, SERVER_PROGRAM};
use pdm_protocol::methods::Done;
use pdm_protocol::{ServerUpdate, UpdatePart, UpdateState, UpdateTo};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

/// How often what the updater says is looked at.
const LOOK: Duration = Duration::from_secs(1);
/// How long the updater may take to begin.
const BEGINS_WITHIN: Duration = Duration::from_secs(30);
/// An update older than this is not under way any more, whatever was said.
const LONGEST_MS: i64 = 2 * 3_600_000;
/// One announced from a computer stops this server well within this, or failed
/// before it did.
const BY_HAND_MS: i64 = 3 * 60_000;

/// The update under way or the last one, and where the updater is.
pub struct Updates {
    /// The folder shared with the updater; none where there is none.
    dir: Option<PathBuf>,
    now: watch::Sender<Option<ServerUpdate>>,
    /// One ask at a time.
    asking: Mutex<()>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

fn read(dir: &Path) -> Option<ServerUpdate> {
    let said = std::fs::read(dir.join("said/state.json")).ok()?;
    serde_json::from_slice(&said).ok()
}

impl Updates {
    pub fn new(dir: Option<PathBuf>) -> Updates {
        let now = dir.as_deref().and_then(read);
        Updates {
            dir,
            now: watch::Sender::new(now),
            asking: Mutex::new(()),
        }
    }

    /// Whether the updater is there to be asked.
    pub fn ready(&self) -> bool {
        self.dir
            .as_ref()
            .is_some_and(|d| d.join("said/ready").is_file())
    }

    /// The update under way, or the last one.
    pub fn now(&self) -> Option<ServerUpdate> {
        self.now.borrow().clone()
    }

    pub fn running(&self) -> Option<ServerUpdate> {
        self.now().filter(|u| {
            let longest = if u.by_hand { BY_HAND_MS } else { LONGEST_MS };
            u.running() && now_ms() - u.began < longest
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<ServerUpdate>> {
        self.now.subscribe()
    }

    fn tell(&self, u: ServerUpdate) {
        self.now.send_if_modified(|now| {
            let new = now.as_ref() != Some(&u);
            *now = Some(u);
            new
        });
    }

    /// Looks at what the updater says: what it has told since is told on, and
    /// an ask it never took is taken back.
    fn look(&self) {
        let Some(dir) = &self.dir else { return };
        let asked = self.now();
        match read(dir) {
            // an earlier update's, until the one just asked for begins
            Some(u) if asked.as_ref().is_none_or(|a| u.began >= a.began) => self.tell(u),
            _ => {
                let Some(mut u) = asked.filter(|a| a.running() && !a.by_hand) else {
                    return;
                };
                if now_ms() - u.began > BEGINS_WITHIN.as_millis() as i64 {
                    let _ = std::fs::remove_file(dir.join("asked/request"));
                    log::warn!("the updater did not begin the update to {}", u.to);
                    u.state = UpdateState::Failed;
                    u.put_back = true;
                    self.tell(u);
                }
            }
        }
    }

    /// [`Self::look`], for as long as the server runs.
    pub fn watch(self: std::sync::Arc<Self>) {
        if self.dir.is_none() {
            return;
        }
        tokio::spawn(async move {
            let mut every = tokio::time::interval(LOOK);
            loop {
                every.tick().await;
                let it = self.clone();
                if tokio::task::spawn_blocking(move || it.look())
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
    }

    /// Leaves `to` for the updater.
    fn ask(&self, to: &str) -> Result<ServerUpdate> {
        let _one = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        let Some(dir) = self.dir.as_ref().filter(|_| self.ready()) else {
            return Err(Failure::conflict(format!(
                "This {PDM} server has no updater. It is updated by hand."
            )));
        };
        // the last one may have ended since it was looked at
        self.look();
        if self.running().is_some() {
            return Err(Failure::conflict(format!("{PDM} is being updated already")));
        }
        // a version alone: it becomes a part of an image's name
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c);
        if !to.chars().all(plain) || !pdm_protocol::newer(to, crate::VERSION) {
            return Err(Failure::invalid(format!(
                "{PDM} {} is not older than {to}",
                crate::VERSION
            )));
        }
        let u = ServerUpdate {
            from: crate::VERSION.to_owned(),
            to: to.to_owned(),
            part: UpdatePart::Download,
            state: UpdateState::Running,
            put_back: false,
            began: now_ms(),
            by_hand: false,
        };
        let (new, request) = (dir.join("asked/new"), dir.join("asked/request"));
        std::fs::write(&new, format!("{to}\n{}\n", u.began))
            .and_then(|()| std::fs::rename(&new, &request))
            .map_err(|e| {
                log::error!("the updater could not be asked: {e}");
                Failure::internal("The updater could not be asked")
            })?;
        self.tell(u.clone());
        Ok(u)
    }
}

/// `update.start`.
pub async fn start(s: &AppState, caller: &Caller, req: UpdateTo) -> Result<ServerUpdate> {
    if !caller.admin {
        return Err(Failure::forbidden(format!(
            "Only an admin can update {PDM}"
        )));
    }
    let to = req.to.trim().to_owned();
    let u = s.updates.ask(&to)?;
    log::info!("an update to {to} was asked for");
    said_by(s, caller, "server.update", &to).await;
    Ok(u)
}

/// `update.announce`.
pub async fn announce(s: &AppState, caller: &Caller, req: UpdateTo) -> Result<Done> {
    if !caller.admin {
        return Err(Failure::forbidden(format!(
            "Only an admin can update {PDM}"
        )));
    }
    let to: String = req.to.trim().chars().take(64).collect();
    s.updates.tell(ServerUpdate {
        from: crate::VERSION.to_owned(),
        to: to.clone(),
        part: UpdatePart::Backup,
        state: UpdateState::Running,
        put_back: false,
        began: now_ms(),
        by_hand: true,
    });
    said_by(s, caller, "server.update_by_hand", &to).await;
    Ok(Done {})
}

/// Who updated the server, in its audit; the update goes on without it.
async fn said_by(s: &AppState, caller: &Caller, action: &str, to: &str) {
    let detail = json!({ "from": crate::VERSION, "to": to });
    let kept = async {
        let mut c = s.pool.acquire().await?;
        caller.audit(&mut c, action, caller.org.0, detail).await
    };
    if let Err(e) = kept.await {
        log::warn!("the update was not written to the audit: {e}");
    }
}

/// `GET /v1/updating`, where no proxy answers it from the updater's folder.
pub async fn updating(State(s): State<AppState>) -> Result<Json<ServerUpdate>> {
    s.updates
        .now()
        .map(Json)
        .ok_or_else(|| Failure::not_found(format!("{PDM} is not being updated")))
}

/// The updater, as the image prints it for the machine that runs it.
pub fn script() -> String {
    include_str!("updater.sh")
        .replace("@ID@", PDM_ID)
        .replace("@VAR@", &PDM_ID.to_uppercase())
        .replace("@PDM@", PDM)
        .replace("@APP@", APP)
        .replace("@PROGRAM@", SERVER_PROGRAM)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("updates-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("asked")).unwrap();
        std::fs::create_dir_all(dir.join("said")).unwrap();
        dir
    }

    #[test]
    fn an_ask_is_left_for_the_updater_once() {
        let dir = folder();
        let u = Updates::new(Some(dir.clone()));
        assert!(u.ask("99.0.0").is_err(), "no updater there");
        std::fs::write(dir.join("said/ready"), "1").unwrap();
        for not in [
            "0.0.1",
            crate::VERSION,
            "latest",
            "99.0.0; reboot",
            "99.0.0-a;b",
            "",
        ] {
            assert!(u.ask(not).is_err(), "{not}");
        }
        assert!(!dir.join("asked/request").exists());
        let asked = u.ask("99.0.0").unwrap();
        let left = std::fs::read_to_string(dir.join("asked/request")).unwrap();
        assert_eq!(left, format!("99.0.0\n{}\n", asked.began));
        assert!(u.ask("99.0.1").is_err(), "one at a time");
        // what the updater says takes over, and an earlier update's does not
        let say = |began: i64, state: &str| {
            let s = format!(
                r#"{{"from":"1.0.0","to":"99.0.0","part":"start","state":"{state}","put_back":false,"began":{began}}}"#
            );
            std::fs::write(dir.join("said/state.json"), s).unwrap();
        };
        say(asked.began - 5, "done");
        u.look();
        assert_eq!(u.now(), Some(asked.clone()));
        say(asked.began, "running");
        u.look();
        assert_eq!(u.now().unwrap().part, UpdatePart::Start);
        say(asked.began, "done");
        u.look();
        assert!(u.running().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_script_names_the_product() {
        let s = script();
        for left in ["@ID@", "@VAR@", "@PDM@", "@APP@", "@PROGRAM@"] {
            assert!(!s.contains(left), "{left}");
        }
    }
}
