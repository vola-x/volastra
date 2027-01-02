//! What is new in a release, as its user reads it: three short lists, written
//! by hand for each release (`scripts/release/notes/`) and carried by the
//! list of releases, so an app shows them before it installs the release.

use crate::{List, Version};
use serde::{Deserialize, Serialize};

/// Plain text, each entry a line. A release has any of the three.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// The few that are worth installing it for.
    pub features: Vec<Feature>,
    pub minor: Vec<String>,
    pub fixes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feature {
    pub name: String,
    pub line: String,
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.features.is_empty() && self.minor.is_empty() && self.fixes.is_empty()
    }
}

/// What is new in `to`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct News {
    /// The version it is new since, where that is known: every release after
    /// it is counted in.
    pub from: Option<Version>,
    pub to: Version,
    pub notes: Notes,
}

impl News {
    /// Everything new to someone who goes from `from` to `to`, the newest
    /// first. A withdrawn release between them counts: what it brought is in
    /// the ones after it, whose own notes do not say it again.
    pub fn since(list: &List, from: &Version, to: &Version) -> News {
        let mut passed: Vec<_> = list
            .releases
            .iter()
            .filter(|r| r.version > *from && r.version <= *to)
            .collect();
        passed.sort_by(|a, b| b.version.cmp(&a.version));
        let mut notes = Notes::default();
        for r in passed {
            notes.features.extend(r.notes.features.iter().cloned());
            notes.minor.extend(r.notes.minor.iter().cloned());
            notes.fixes.extend(r.notes.fixes.iter().cloned());
        }
        News {
            from: Some(from.clone()),
            to: to.clone(),
            notes,
        }
    }

    /// What is new in `version` itself; none where the list does not say.
    pub fn of(list: &List, version: &Version) -> Option<News> {
        let release = list.releases.iter().find(|r| r.version == *version)?;
        (!release.notes.is_empty()).then(|| News {
            from: None,
            to: version.clone(),
            notes: release.notes.clone(),
        })
    }
}
