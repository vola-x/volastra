//! An item's releases in the order they were made: a release is a revision on the version it released, a tag as
//! a prototype's is, never a line of its own; the Releases view draws them
//! as one stream, and the compare of one starts from the release made just
//! before it. A release "not built on" the one before is one whose version
//! does not come from that release's version, so it leaves out what that
//! one had. No GPUI.

use pdm_protocol::{ReleaseId, Revision, Version, VersionId};
use std::collections::{HashMap, HashSet};

/// A release and the version it released.
#[derive(Clone, Copy, Debug)]
pub struct Released<'a> {
    pub revision: &'a Revision,
    pub version: &'a Version,
}

/// Every release of an item's versions, at either level, newest first.
pub fn releases<'a>(versions: impl IntoIterator<Item = &'a Version>) -> Vec<Released<'a>> {
    let mut all: Vec<Released> = versions
        .into_iter()
        .flat_map(|v| {
            v.revisions.iter().map(move |r| Released {
                revision: r,
                version: v,
            })
        })
        .collect();
    all.sort_by_key(|r| std::cmp::Reverse((r.revision.at, r.version.number)));
    all
}

/// The release made just before `release`, of either level.
pub fn before(versions: &[Version], release: ReleaseId) -> Option<Released<'_>> {
    let all = releases(versions);
    let at = all.iter().position(|r| r.revision.release == release)?;
    all.get(at + 1).copied()
}

/// A version's newest release, if it was released.
pub fn newest(v: &Version) -> Option<&Revision> {
    v.revisions.iter().max_by_key(|r| r.at)
}

/// Whether `version` is `ancestor` or comes from it, its parents followed
/// back (a branch's first version's parent is the version it began at) and
/// the versions merged into them.
pub fn built_on(versions: &[Version], version: VersionId, ancestor: VersionId) -> bool {
    history(versions, version).contains(&ancestor)
}

/// `version` and every version it comes from, through its parents and what
/// was merged into them.
pub fn history(versions: &[Version], version: VersionId) -> HashSet<VersionId> {
    let by_id: HashMap<VersionId, &Version> = versions.iter().map(|v| (v.id, v)).collect();
    let mut seen = HashSet::new();
    let mut at = vec![version];
    while let Some(id) = at.pop() {
        // one met already has had its own followed: a cycle would be the
        // server's fault, and ends here
        if seen.insert(id)
            && let Some(v) = by_id.get(&id)
        {
            at.extend(v.parent);
            at.extend(v.merged);
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::*;

    fn version(n: u32, branch: BranchId, parent: Option<VersionId>) -> Version {
        Version {
            id: VersionId::new(),
            item: ItemId(uuid::Uuid::nil()),
            branch,
            number: n,
            parent,
            merged: None,
            file: FileRef {
                sha256: "0".repeat(64),
                size: 1,
            },
            manifest: Manifest::default(),
            message: format!("v{n}"),
            copied_from: None,
            created_by: UserRef {
                id: UserId::new(),
                name: "Ada".into(),
            },
            created_at: i64::from(n),
            revisions: vec![],
            in_review: None,
        }
    }

    fn release(v: &mut Version, level: Level, label: &str, at: i64) -> ReleaseId {
        let id = ReleaseId::new();
        v.revisions.push(Revision {
            item: v.item,
            level,
            label: label.into(),
            version: v.id,
            release: id,
            at,
            obsolete: false,
        });
        id
    }

    /// v1-v3 on the first branch, v4-v5 on a branch from v2; P1 on v2,
    /// then 1.0.0 on v4, 1.1.0 on v3 and 1.2.0 on v5, in that order.
    #[test]
    fn releases_run_in_the_order_made_and_say_what_they_are_built_on() {
        let (a, b) = (BranchId::new(), BranchId::new());
        let v1 = version(1, a, None);
        let mut v2 = version(2, a, Some(v1.id));
        let mut v3 = version(3, a, Some(v2.id));
        let mut v4 = version(4, b, Some(v2.id));
        let mut v5 = version(5, b, Some(v4.id));
        let p1 = release(&mut v2, Level::Prototype, "P1", 10);
        let r100 = release(&mut v4, Level::Production, "1.0.0", 20);
        let r110 = release(&mut v3, Level::Production, "1.1.0", 30);
        let r120 = release(&mut v5, Level::Production, "1.2.0", 40);
        let vs = vec![v1, v2, v3, v4, v5];
        let labels: Vec<&str> = releases(&vs)
            .iter()
            .map(|r| r.revision.label.as_str())
            .collect();
        assert_eq!(labels, ["1.2.0", "1.1.0", "1.0.0", "P1"]);
        // the one before is the one made before, whatever its level
        assert_eq!(before(&vs, r120).unwrap().revision.release, r110);
        assert_eq!(before(&vs, r100).unwrap().revision.release, p1);
        assert!(before(&vs, p1).is_none());
        // 1.2.0 (v5, from v4) is built on 1.0.0 (v4), not on 1.1.0 (v3)
        assert!(built_on(&vs, vs[4].id, vs[3].id));
        assert!(!built_on(&vs, vs[4].id, vs[2].id));
        // every version is built on itself and on the first
        assert!(built_on(&vs, vs[2].id, vs[2].id));
        assert!(built_on(&vs, vs[4].id, vs[0].id));
        assert_eq!(newest(&vs[3]).unwrap().label, "1.0.0");
        assert!(newest(&vs[0]).is_none());
    }
}
