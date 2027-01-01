//! An update of the server itself: asked for by an Admin, done by the updater
//! beside it (`imbrex-server updater`), and told to everyone connected.
//!
//! What is here is read by apps and servers of other versions of the API,
//! since an update is how the two come to match: only ever added to.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Where an update is told while the server is away: its proxy answers it,
/// with a [`ServerUpdate`].
pub const UPDATING: &str = "/v1/updating";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePart {
    /// The new version is downloaded: the server still answers.
    Download,
    /// The server is stopped and its database copied.
    Backup,
    /// The new version starts, its database migrated.
    Start,
    /// It did not: the earlier version and its database are put back.
    PutBack,
    /// A part this version does not know.
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    Running,
    Done,
    /// `part` is the one that failed.
    #[serde(other)]
    Failed,
}

/// An update of the server, as it goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerUpdate {
    pub from: String,
    pub to: String,
    pub part: UpdatePart,
    pub state: UpdateState,
    /// The earlier version is running again, after one that failed.
    #[serde(default)]
    pub put_back: bool,
    /// When it was asked for, in milliseconds since 1970: which update it is.
    pub began: i64,
    /// Done from a computer, not by the updater: nothing tells how it goes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
}

impl ServerUpdate {
    pub fn running(&self) -> bool {
        self.state == UpdateState::Running
    }
}

/// The version to update to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateTo {
    pub to: String,
}

/// `a` against `b` as versions (`0.1.2`, `0.2.0-beta`), a pre-release before
/// its release; none when either is not one.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    fn parts(v: &str) -> Option<([u32; 3], Option<&str>)> {
        let v = v.trim().trim_start_matches('v');
        let v = v.split('+').next()?;
        let (numbers, pre) = match v.split_once('-') {
            Some((n, p)) if !p.is_empty() => (n, Some(p)),
            Some(_) => return None,
            None => (v, None),
        };
        let mut n = numbers.split('.').map(|p| p.parse::<u32>().ok());
        let whole = [n.next()??, n.next()??, n.next()??];
        n.next().is_none().then_some((whole, pre))
    }
    let ((a, a_pre), (b, b_pre)) = (parts(a)?, parts(b)?);
    Some(a.cmp(&b).then_with(|| match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let word = |w: &str| w.parse::<u32>().map_err(|_| w.to_owned());
            // numbers before words, and as numbers
            let (mut a, mut b) = (a.split('.').map(word), b.split('.').map(word));
            loop {
                break match (a.next(), b.next()) {
                    (None, None) => Ordering::Equal,
                    (None, Some(_)) => Ordering::Less,
                    (Some(_), None) => Ordering::Greater,
                    (Some(a), Some(b)) => match a.cmp(&b) {
                        Ordering::Equal => continue,
                        o => o,
                    },
                };
            }
        }
    }))
}

/// Whether `a` is a newer version than `b`; not when either is not one.
pub fn newer(a: &str, b: &str) -> bool {
    compare_versions(a, b) == Some(Ordering::Greater)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_people_read_them() {
        for (older, later) in [
            ("0.1.1-beta", "0.1.2-beta"),
            ("0.1.2-beta", "0.1.2"),
            ("0.1.2-alpha", "0.1.2-beta"),
            ("0.1.2-beta.2", "0.1.2-beta.10"),
            ("0.1.2-beta", "0.1.2-beta.1"),
            ("0.9.9", "0.10.0"),
            ("v0.1.1", "0.1.2"),
        ] {
            assert!(newer(later, older), "{later} over {older}");
            assert!(!newer(older, later), "{older} over {later}");
        }
        assert!(!newer("0.1.2", "0.1.2"));
        for not in ["latest", "0.1", "0.1.2.3", "0.1.2-", "5620330f"] {
            assert!(!newer(not, "0.0.1") && !newer("9.9.9", not), "{not}");
        }
    }

    #[test]
    fn what_the_updater_writes_reads() {
        let said = r#"{"from":"0.1.2-beta","to":"0.1.3-beta","part":"put_back","state":"running","put_back":false,"began":1767240000000}"#;
        let u: ServerUpdate = serde_json::from_str(said).unwrap();
        assert!(u.running() && u.part == UpdatePart::PutBack && !u.by_hand);
        // a later updater's part, which this version has no name for
        let u: ServerUpdate =
            serde_json::from_str(&said.replace("put_back\",\"state", "check\",\"state")).unwrap();
        assert_eq!(u.part, UpdatePart::Other);
    }
}
