//! An item's versions as a graph (All versions, or Revisions with the rest
//! folded or dimmed; This Part's too): one row per version, newest first. A branch goes straight on in the lane of the branch it came
//! from, as git draws it, unless something else runs there above where it
//! began; else it curves out of the version it was branched from into a
//! lane of its own. Each branch's name sits on its latest version, so a
//! lane two branches share says where one ends. Work not committed sits
//! above its branch's head as a dashed ring, and a branch with nothing
//! committed on it yet has that row too, its line dashed from the version
//! it began at. A release, of either level, is a tag on the version it
//! released (no lane of its own for main, which drew a release apart from
//! its version), and the Releases view draws the releases alone, in the
//! order they were made, on one line (`pdm_releases`). No GPUI: `pdm_tab`
//! draws what this lays out.

use crate::pdm_view::{Others, Versions};
use cad_words::ui::pdm_graph as words;
use pdm_protocol::{Branch, BranchId, Lock, Revision, Version, VersionId};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a row of the graph is.
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// Work on a branch not committed yet: the user's here (`mine`), or
    /// the lock holder's. `started`: a branch with nothing committed on it
    /// and no changes here, which shows by its name (else it would have no
    /// row at all, only an empty lane).
    Work {
        branch: BranchId,
        lock: Option<Lock>,
        mine: bool,
        started: bool,
    },
    /// A committed version.
    Version {
        id: VersionId,
        number: u32,
        /// Its newest release, of either level: the tag beside its message.
        revision: Option<Revision>,
        /// Shown dimmed (Revisions, the others dimmed).
        dim: bool,
        /// The branch whose latest version it is: its name beside it.
        head_of: Option<BranchId>,
    },
    /// Versions folded away between two revisions: how many, on how many
    /// branches; `first` opens them.
    Fold {
        count: usize,
        branches: usize,
        first: VersionId,
    },
    /// The oldest versions folded at the bottom: v1 – v5.
    Early { from: u32, to: u32 },
    /// A release (the Releases view): its revision and the version it
    /// released, `of_lane` the lane that version's branch has in the
    /// graph, to colour it so.
    Release {
        revision: Revision,
        version: VersionId,
        number: u32,
        of_lane: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    /// Its lane (0 is the first branch's).
    pub lane: usize,
}

/// A line between two rows.
#[derive(Clone, Debug, PartialEq)]
pub enum Edge {
    /// Along a lane, from row `a` down to row `b`.
    Straight {
        lane: usize,
        a: usize,
        b: usize,
        dashed: bool,
    },
    /// A branch leaving its parent: from `parent` (row, lane) curving up
    /// into `lane`, reaching it at `row`; `dashed` to a branch with nothing
    /// committed on it yet.
    Fork {
        from_row: usize,
        from_lane: usize,
        row: usize,
        lane: usize,
        dashed: bool,
    },
    /// A branch merged into another: from the version merged
    /// (row, lane), curving up into the version that merged it.
    Merge {
        from_row: usize,
        from_lane: usize,
        row: usize,
        lane: usize,
    },
    /// The Releases view's line, from row `a` down to row `b`.
    Stream { a: usize, b: usize },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub rows: Vec<Row>,
    pub edges: Vec<Edge>,
    /// How many lanes.
    pub lanes: usize,
}

/// What to lay out.
pub struct Input<'a> {
    pub versions: &'a [Version],
    pub branches: &'a [Branch],
    /// Branches with work open here not committed yet (the working copies
    /// that changed).
    pub working: &'a BTreeSet<BranchId>,
    /// This computer's device, to tell its locks.
    pub me: Option<pdm_protocol::UserId>,
    pub mode: Versions,
    pub others: Others,
    /// Folds opened, by their first version.
    pub unfolded: &'a BTreeSet<VersionId>,
    /// The oldest versions shown rather than folded.
    pub early: bool,
    /// How many of the newest versions show before the rest fold into
    /// v1 – vN (All versions).
    pub keep: usize,
    /// Only this branch and those it came from, and in
    /// the Releases view only their releases.
    pub only: Option<BranchId>,
}

/// `branch` and the branches it came from, following each one's `from`
/// back to the first.
pub fn lineage(branches: &[Branch], versions: &[Version], branch: BranchId) -> BTreeSet<BranchId> {
    let mut out = BTreeSet::new();
    let mut at = Some(branch);
    while let Some(b) = at.filter(|b| out.insert(*b)) {
        at = branches
            .iter()
            .find(|x| x.id == b)
            .and_then(|x| x.from)
            .and_then(|f| versions.iter().find(|v| v.id == f))
            .map(|v| v.branch);
    }
    out
}

/// `branches` as they began, the first branch before the others.
fn in_order<'a>(
    branches: impl Iterator<Item = &'a Branch>,
    versions: &[&Version],
) -> Vec<&'a Branch> {
    let first_number = |b: &Branch| {
        versions
            .iter()
            .filter(|v| v.branch == b.id)
            .map(|v| v.number)
            .min()
            .unwrap_or(u32::MAX)
    };
    let mut order: Vec<&Branch> = branches.collect();
    order.sort_by_key(|b| (b.from.is_some(), first_number(b)));
    order
}

/// The lane `branch` has in the whole graph, for its colour elsewhere (a
/// tab's pill is the graph's).
pub fn lane_of(
    branches: &[Branch],
    versions: &[Version],
    working: &BTreeSet<BranchId>,
    me: Option<pdm_protocol::UserId>,
    branch: BranchId,
) -> usize {
    let versions: Vec<&Version> = versions.iter().collect();
    let order = in_order(branches.iter(), &versions);
    let work = work_rows(&order, &versions, working, me);
    lanes(&order, &versions, &work)
        .get(&branch)
        .copied()
        .unwrap_or(0)
}

pub fn layout(i: &Input) -> Graph {
    // only a branch and where it came from, when asked (one there is)
    let kept = i
        .only
        .filter(|b| i.branches.iter().any(|x| x.id == *b))
        .map(|b| lineage(i.branches, i.versions, b));
    let shown = |b: BranchId| kept.as_ref().is_none_or(|k| k.contains(&b));
    let mut versions: Vec<&Version> = i.versions.iter().filter(|v| shown(v.branch)).collect();
    versions.sort_by_key(|v| std::cmp::Reverse(v.number));
    // the first branch, then the others in the order they began
    let order = in_order(i.branches.iter().filter(|b| shown(b.id)), &versions);
    // work not committed: the user's here first, then others' locks; a
    // branch with nothing committed on it has its row whatever its lock
    let work = work_rows(&order, &versions, i.working, i.me);
    let lane_of = lanes(&order, &versions, &work);
    let lane = |b: BranchId| lane_of.get(&b).copied().unwrap_or(0);
    if i.mode == Versions::Releases {
        return stream(&versions, lane);
    }

    let mut g = Graph {
        lanes: lane_of.values().max().map_or(1, |l| l + 1),
        ..Default::default()
    };
    let head_of = |v: &Version| {
        order
            .iter()
            .find(|b| b.id == v.branch && b.head == v.id)
            .map(|b| b.id)
    };
    for (branch, lock, mine, started) in work {
        g.rows.push(Row {
            kind: RowKind::Work {
                branch,
                lock,
                mine,
                started,
            },
            lane: lane(branch),
        });
    }
    let mut row_of: HashMap<VersionId, usize> = HashMap::new();
    let row_for = |v: &Version, lane: usize, dim: bool| version_row(v, lane, dim, head_of(v));

    // which versions show: all, or (Revisions) the released ones with the
    // rest folded or dimmed
    let released = |v: &Version| !v.revisions.is_empty();
    let mut pending_fold: Vec<&Version> = Vec::new();
    let flush =
        |g: &mut Graph, fold: &mut Vec<&Version>, row_of: &mut HashMap<VersionId, usize>| {
            if fold.is_empty() {
                return;
            }
            let first = fold[0].id;
            if i.unfolded.contains(&first) {
                for v in fold.drain(..) {
                    row_of.insert(v.id, g.rows.len());
                    g.rows.push(row_for(v, lane(v.branch), false));
                }
                return;
            }
            let branches: BTreeSet<BranchId> = fold.iter().map(|v| v.branch).collect();
            g.rows.push(Row {
                kind: RowKind::Fold {
                    count: fold.len(),
                    branches: branches.len(),
                    first,
                },
                lane: lane(fold[0].branch),
            });
            fold.clear();
        };
    let shown_all = i.mode == Versions::All;
    let early_from = if shown_all && !i.early && versions.len() > i.keep + 1 {
        Some(i.keep)
    } else {
        None
    };
    for (n, v) in versions.iter().enumerate() {
        if let Some(k) = early_from
            && n >= k
        {
            let to = versions[k].number;
            let from = versions.last().map(|v| v.number).unwrap_or(1);
            g.rows.push(Row {
                kind: RowKind::Early { from, to },
                lane: lane(versions[k].branch),
            });
            break;
        }
        if shown_all || released(v) {
            flush(&mut g, &mut pending_fold, &mut row_of);
            row_of.insert(v.id, g.rows.len());
            g.rows.push(row_for(v, lane(v.branch), false));
        } else if i.others == Others::Dimmed {
            row_of.insert(v.id, g.rows.len());
            g.rows.push(row_for(v, lane(v.branch), true));
        } else {
            pending_fold.push(v);
        }
    }
    flush(&mut g, &mut pending_fold, &mut row_of);
    edges(&mut g, &order, lane);
    // each merge, where both its versions show (one whose branch was
    // deleted since is in no list)
    for v in &versions {
        if let Some(&row) = row_of.get(&v.id)
            && let Some(&from_row) = v.merged.as_ref().and_then(|m| row_of.get(m))
        {
            g.edges.push(Edge::Merge {
                from_row,
                from_lane: g.rows[from_row].lane,
                row,
                lane: g.rows[row].lane,
            });
        }
    }
    g
}

/// The branches with a row of work (All and Revisions), as `layout` puts
/// them, every branch shown: what a pick of one in the PDM's tab holds to
/// while it lasts (`AppState::pdm_pick`).
pub fn work_branches(
    branches: &[Branch],
    versions: &[Version],
    working: &BTreeSet<BranchId>,
    me: Option<pdm_protocol::UserId>,
) -> Vec<BranchId> {
    let order: Vec<&Branch> = branches.iter().collect();
    let versions: Vec<&Version> = versions.iter().collect();
    work_rows(&order, &versions, working, me)
        .into_iter()
        .map(|w| w.0)
        .collect()
}

/// The rows of work not committed, as (branch, lock, mine, started): the
/// user's here first, then others' locks; a branch with nothing committed
/// on it has its row whatever its lock.
fn work_rows(
    order: &[&Branch],
    versions: &[&Version],
    working: &BTreeSet<BranchId>,
    me: Option<pdm_protocol::UserId>,
) -> Vec<(BranchId, Option<Lock>, bool, bool)> {
    let started = |b: &Branch| !versions.iter().any(|v| v.branch == b.id);
    let mut work: Vec<(BranchId, Option<Lock>, bool, bool)> = Vec::new();
    for b in order {
        let mine_here = working.contains(&b.id);
        let empty = started(b) && !mine_here;
        match &b.lock {
            Some(l) => {
                let mine = Some(l.user.id) == me;
                if mine && !mine_here && !empty {
                    // the user's lock with nothing changed here: its head
                    // is its row
                    continue;
                }
                work.push((b.id, Some(l.clone()), mine, empty && mine));
            }
            None if mine_here => work.push((b.id, None, true, false)),
            None if empty => work.push((b.id, None, false, true)),
            None => {}
        }
    }
    work.sort_by_key(|w| !w.2);
    work
}

/// Each branch's lane (as git draws it). The first branch's is lane 0. A
/// branch goes straight on in the lane of the branch it came from when
/// nothing else runs there above where it began: that branch has nothing
/// committed after it (its head is where this one began), no row of work,
/// and no other branch from it took the lane first. Else it has a lane of
/// its own, in the order branches began.
fn lanes(
    order: &[&Branch],
    versions: &[&Version],
    work: &[(BranchId, Option<Lock>, bool, bool)],
) -> HashMap<BranchId, usize> {
    let mut lane_of: HashMap<BranchId, usize> = HashMap::new();
    let mut carried_on: BTreeSet<BranchId> = BTreeSet::new();
    let mut next = 0;
    for b in order {
        let parent = b
            .from
            .and_then(|f| versions.iter().find(|v| v.id == f))
            .and_then(|v| order.iter().find(|p| p.id == v.branch))
            .filter(|p| {
                Some(p.head) == b.from
                    && !carried_on.contains(&p.id)
                    && !work.iter().any(|w| w.0 == p.id)
            });
        let lane = match parent.and_then(|p| lane_of.get(&p.id).map(|l| (p.id, *l))) {
            Some((p, l)) => {
                carried_on.insert(p);
                l
            }
            None => {
                next += 1;
                next - 1
            }
        };
        lane_of.insert(b.id, lane);
    }
    lane_of
}

/// The lines: each lane's through its rows (a branch carried on in its
/// parent's lane joins that line), a branch in a lane of its own curving
/// out of the version it began at, and work not committed dashed down to
/// its branch's head.
fn edges(g: &mut Graph, order: &[&Branch], lane: impl Fn(BranchId) -> usize) {
    // where each version and work row is
    let row_of: HashMap<VersionId, usize> = g
        .rows
        .iter()
        .enumerate()
        .filter_map(|(n, r)| match r.kind {
            RowKind::Version { id, .. } => Some((id, n)),
            _ => None,
        })
        .collect();
    let work_rows: Vec<(BranchId, usize)> = g
        .rows
        .iter()
        .enumerate()
        .filter_map(|(n, r)| match r.kind {
            RowKind::Work { branch, .. } => Some((branch, n)),
            _ => None,
        })
        .collect();
    let mut by_lane: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (r, row) in g.rows.iter().enumerate() {
        if matches!(
            row.kind,
            RowKind::Version { .. } | RowKind::Fold { .. } | RowKind::Early { .. }
        ) {
            by_lane.entry(row.lane).or_default().push(r);
        }
    }
    // a branch that began a lane of its own: from its `from` version's row
    // into the lane's oldest row, its own oldest (any carried on in its lane
    // after it are newer)
    for b in order {
        let l = lane(b.id);
        let Some(fr) = b.from.and_then(|f| row_of.get(&f).copied()) else {
            continue;
        };
        let from_lane = g.rows[fr].lane;
        if from_lane == l {
            continue;
        }
        let Some(&bottom) = by_lane.get(&l).and_then(|r| r.last()) else {
            continue;
        };
        g.edges.push(Edge::Fork {
            from_row: fr,
            from_lane,
            row: bottom,
            lane: l,
            dashed: false,
        });
    }
    for (&l, rows) in &by_lane {
        if let (Some(&top), Some(&bottom)) = (rows.first(), rows.last())
            && top != bottom
        {
            g.edges.push(Edge::Straight {
                lane: l,
                a: top,
                b: bottom,
                dashed: false,
            });
        }
    }
    // work not committed: dashed down to its branch's head, or (nothing
    // committed on it yet, its head the version it began at) dashed into
    // that version's lane
    for (branch, wr) in work_rows {
        let head = order.iter().find(|b| b.id == branch).map(|b| b.head);
        let Some(hr) = head.and_then(|h| row_of.get(&h).copied()) else {
            continue;
        };
        let (l, head_lane) = (lane(branch), g.rows[hr].lane);
        g.edges.push(if head_lane == l {
            Edge::Straight {
                lane: l,
                a: wr,
                b: hr,
                dashed: true,
            }
        } else {
            Edge::Fork {
                from_row: hr,
                from_lane: head_lane,
                row: wr,
                lane: l,
                dashed: true,
            }
        });
    }
}

/// The Releases view: the releases of the versions shown, newest first,
/// on one line; each says the lane of its version's branch.
fn stream(versions: &[&Version], lane: impl Fn(BranchId) -> usize) -> Graph {
    let rows: Vec<Row> = crate::pdm_releases::releases(versions.iter().copied())
        .into_iter()
        .map(|r| Row {
            kind: RowKind::Release {
                revision: r.revision.clone(),
                version: r.version.id,
                number: r.version.number,
                of_lane: lane(r.version.branch),
            },
            lane: 0,
        })
        .collect();
    let edges = if rows.len() > 1 {
        vec![Edge::Stream {
            a: 0,
            b: rows.len() - 1,
        }]
    } else {
        vec![]
    };
    Graph {
        rows,
        edges,
        lanes: 1,
    }
}

/// Whether `branch` can be deleted, as far as this computer knows
/// (the server also refuses one another item uses): how
/// many versions go with it, or why not. As git deletes a branch: only
/// one nothing was started from, never the item's only one, none of
/// whose versions was released or waits for review, and not one someone
/// else has locked (the user's, from any of their computers).
pub fn deletable(
    versions: &[Version],
    branches: &[Branch],
    branch: BranchId,
    me: Option<pdm_protocol::UserId>,
) -> Result<usize, cad_words::Text> {
    let b = branches
        .iter()
        .find(|b| b.id == branch)
        .ok_or(words::THAT_BRANCH_IS_GONE)?;
    let name = &b.name;
    if branches.len() <= 1 {
        return Err(words::name_is_the_items_only_branch(&name));
    }
    let mut own: Vec<&Version> = versions.iter().filter(|v| v.branch == branch).collect();
    own.sort_by_key(|v| v.number);
    let ids: BTreeSet<VersionId> = own.iter().map(|v| v.id).collect();
    if let Some(child) = branches
        .iter()
        .find(|c| c.from.is_some_and(|f| ids.contains(&f)))
    {
        return Err(words::name_was_started_from_name2(&child.name, &name));
    }
    if let Some((v, r)) = own
        .iter()
        .find_map(|v| v.revisions.iter().max_by_key(|r| r.at).map(|r| (v, r)))
    {
        return Err(words::v_number_of_name_is_released(
            &r.label, &name, &v.number,
        ));
    }
    if let Some(v) = own.iter().find(|v| v.in_review.is_some()) {
        return Err(words::v_number_of_name_waits_for(&name, &v.number));
    }
    match &b.lock {
        Some(l) if Some(l.user.id) != me => Err(words::name_has_name2_locked(&l.user.name, &name)),
        _ => Ok(own.len()),
    }
}

fn version_row(v: &Version, lane: usize, dim: bool, head_of: Option<BranchId>) -> Row {
    Row {
        kind: RowKind::Version {
            id: v.id,
            number: v.number,
            revision: crate::pdm_releases::newest(v).cloned(),
            dim,
            head_of,
        },
        lane,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::*;

    fn user(name: &str) -> UserRef {
        UserRef {
            id: UserId::new(),
            name: name.into(),
        }
    }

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
            created_by: user("Ada"),
            created_at: i64::from(n),
            revisions: vec![],
            in_review: None,
        }
    }

    fn release(v: &mut Version, level: Level, label: &str) {
        v.revisions.push(Revision {
            item: v.item,
            level,
            label: label.into(),
            version: v.id,
            release: ReleaseId::new(),
            at: i64::from(v.number),
            obsolete: false,
        });
    }

    /// The first branch v1-v4, a branch from v2 with v5, main at v3.
    fn item() -> (Vec<Version>, Vec<Branch>) {
        let (b1, b2) = (BranchId::new(), BranchId::new());
        let v1 = version(1, b1, None);
        let v2 = version(2, b1, Some(v1.id));
        let mut v3 = version(3, b1, Some(v2.id));
        release(&mut v3, Level::Production, "A");
        let v4 = version(4, b1, Some(v3.id));
        let v5 = version(5, b2, Some(v2.id));
        let branches = vec![
            Branch {
                id: b1,
                item: v1.item,
                name: "first".into(),
                from: None,
                head: v4.id,
                lock: None,
            },
            Branch {
                id: b2,
                item: v1.item,
                name: "other".into(),
                from: Some(v2.id),
                head: v5.id,
                lock: None,
            },
        ];
        (vec![v1, v2, v3, v4, v5], branches)
    }

    fn input<'a>(
        vs: &'a [Version],
        bs: &'a [Branch],
        working: &'a BTreeSet<BranchId>,
        unfolded: &'a BTreeSet<VersionId>,
        mode: Versions,
        others: Others,
    ) -> Input<'a> {
        Input {
            versions: vs,
            branches: bs,
            working,
            me: None,
            mode,
            others,
            unfolded,
            early: false,
            keep: 10,
            only: None,
        }
    }

    fn numbers(g: &Graph) -> Vec<String> {
        g.rows
            .iter()
            .map(|r| match &r.kind {
                RowKind::Work { .. } => format!("work@{}", r.lane),
                RowKind::Version { number, dim, .. } => {
                    format!("v{number}@{}{}", r.lane, if *dim { "~" } else { "" })
                }
                RowKind::Fold { count, .. } => format!("fold{count}@{}", r.lane),
                RowKind::Early { from, to } => format!("v{from}-v{to}"),
                RowKind::Release { revision, .. } => format!("release {}", revision.label),
            })
            .collect()
    }

    /// Releases `v` at production as `label` at time `at`.
    fn release_at(v: &mut Version, label: &str, at: i64) {
        release(v, Level::Production, label);
        v.revisions.last_mut().unwrap().at = at;
    }

    /// V1-v3 on the first branch, v4 on a branch from v2; v4 released at
    /// production, then (later) v3.
    fn released_out_of_order(more: bool) -> (Vec<Version>, Vec<Branch>) {
        let (b1, b2) = (BranchId::new(), BranchId::new());
        let v1 = version(1, b1, None);
        let v2 = version(2, b1, Some(v1.id));
        let mut v3 = version(3, b1, Some(v2.id));
        let mut v4 = version(4, b2, Some(v2.id));
        release_at(&mut v4, "1.0.0", 10);
        release_at(&mut v3, "1.1.0", 20);
        let mut vs = vec![v1, v2, v3, v4];
        // the first branch carried on above v3 before v3 was released
        if more {
            vs.push(version(5, b1, Some(vs[2].id)));
        }
        let head1 = vs
            .iter()
            .rev()
            .find(|v| v.branch == b1)
            .map(|v| v.id)
            .unwrap();
        let bs = vec![
            Branch {
                id: b1,
                item: vs[0].item,
                name: "first".into(),
                from: None,
                head: head1,
                lock: None,
            },
            Branch {
                id: b2,
                item: vs[0].item,
                name: "other".into(),
                from: Some(vs[1].id),
                head: vs[3].id,
                lock: None,
            },
        ];
        (vs, bs)
    }

    #[test]
    fn releases_are_tags_on_their_versions_and_the_releases_view_runs_them_in_order() {
        let (vs, bs) = released_out_of_order(true);
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        // no lane for main: the versions alone, each release on its own
        assert_eq!(numbers(&g), ["v5@0", "v4@1", "v3@0", "v2@0", "v1@0"]);
        assert_eq!(g.lanes, 2);
        let tag = |row: usize| match &g.rows[row].kind {
            RowKind::Version { revision, .. } => revision.as_ref().map(|r| r.label.clone()),
            _ => None,
        };
        assert_eq!(tag(1).as_deref(), Some("1.0.0"));
        assert_eq!(tag(2).as_deref(), Some("1.1.0"));
        assert_eq!(tag(0), None);
        // the Releases view: in the order made, newest first, on one line,
        // each saying its version's branch's lane
        let g = layout(&input(&vs, &bs, &w, &u, Versions::Releases, Others::Folded));
        assert_eq!(numbers(&g), ["release 1.1.0", "release 1.0.0"]);
        assert!(matches!(
            g.rows[0].kind,
            RowKind::Release {
                number: 3,
                of_lane: 0,
                ..
            }
        ));
        assert!(matches!(
            g.rows[1].kind,
            RowKind::Release {
                number: 4,
                of_lane: 1,
                ..
            }
        ));
        assert_eq!(g.edges, [Edge::Stream { a: 0, b: 1 }]);
        assert_eq!(g.lanes, 1);
    }

    #[test]
    fn versions_are_newest_first_each_branch_in_its_lane() {
        let (vs, bs) = item();
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["v5@1", "v4@0", "v3@0", "v2@0", "v1@0"]);
        // the branch forks from v2 (row 3) into lane 1 at v5 (row 0)
        assert!(g.edges.contains(&Edge::Fork {
            from_row: 3,
            from_lane: 0,
            row: 0,
            lane: 1,
            dashed: false
        }));
        // v3's release is its tag
        assert!(matches!(
            &g.rows[2].kind,
            RowKind::Version { revision: Some(r), .. } if r.label == "A"
        ));
    }

    #[test]
    fn revisions_fold_or_dim_the_rest() {
        let (vs, bs) = item();
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(
            &vs,
            &bs,
            &w,
            &u,
            Versions::Revisions,
            Others::Folded,
        ));
        assert_eq!(numbers(&g), ["fold2@1", "v3@0", "fold2@0"]);
        let RowKind::Fold { branches, .. } = &g.rows[0].kind else {
            panic!()
        };
        assert_eq!(*branches, 2);
        let g = layout(&input(
            &vs,
            &bs,
            &w,
            &u,
            Versions::Revisions,
            Others::Dimmed,
        ));
        assert_eq!(numbers(&g), ["v5@1~", "v4@0~", "v3@0", "v2@0~", "v1@0~"]);
        // a fold opened shows its versions
        let first = vs[4].id;
        let u: BTreeSet<VersionId> = [first].into();
        let g = layout(&input(
            &vs,
            &bs,
            &w,
            &u,
            Versions::Revisions,
            Others::Folded,
        ));
        assert_eq!(numbers(&g), ["v5@1", "v4@0", "v3@0", "fold2@0"]);
    }

    #[test]
    fn work_not_committed_sits_above_its_head_dashed() {
        let (vs, mut bs) = item();
        bs[1].lock = Some(Lock {
            branch: bs[1].id,
            user: user("Chloe"),
            device: DeviceRef {
                id: DeviceId::new(),
                name: "x".into(),
            },
            taken_at: 9,
        });
        let w: BTreeSet<BranchId> = [bs[0].id].into();
        let u = BTreeSet::new();
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        // the user's own first, then Chloe's
        assert_eq!(&numbers(&g)[..3], ["work@0", "work@1", "v5@1"]);
        assert!(g.edges.contains(&Edge::Straight {
            lane: 0,
            a: 0,
            b: 3,
            dashed: true
        }));
    }

    #[test]
    fn a_branch_with_nothing_committed_shows_dashed_from_where_it_began() {
        let (vs, mut bs) = item();
        let me = user("Ada");
        // started from v3, locked here, nothing committed or changed
        let b3 = BranchId::new();
        bs.push(Branch {
            id: b3,
            item: vs[0].item,
            name: "longer-flange".into(),
            from: Some(vs[2].id),
            head: vs[2].id,
            lock: Some(Lock {
                branch: b3,
                user: me.clone(),
                device: DeviceRef {
                    id: DeviceId::new(),
                    name: "x".into(),
                },
                taken_at: 9,
            }),
        });
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let mut i = input(&vs, &bs, &w, &u, Versions::All, Others::Folded);
        i.me = Some(me.id);
        let g = layout(&i);
        // its own row in its own lane, above everything, by its name
        assert_eq!(
            numbers(&g),
            ["work@2", "v5@1", "v4@0", "v3@0", "v2@0", "v1@0"]
        );
        assert!(matches!(
            &g.rows[0].kind,
            RowKind::Work {
                started: true,
                mine: true,
                ..
            }
        ));
        assert_eq!(g.lanes, 3);
        // dashed from v3, where it began
        assert!(g.edges.contains(&Edge::Fork {
            from_row: 3,
            from_lane: 0,
            row: 0,
            lane: 2,
            dashed: true
        }));
        // changed here: the user's changes, still dashed from v3
        let w: BTreeSet<BranchId> = [b3].into();
        let mut i = input(&vs, &bs, &w, &u, Versions::All, Others::Folded);
        i.me = Some(me.id);
        let g = layout(&i);
        assert!(matches!(
            &g.rows[0].kind,
            RowKind::Work { started: false, .. }
        ));
        assert!(g.edges.contains(&Edge::Fork {
            from_row: 3,
            from_lane: 0,
            row: 0,
            lane: 2,
            dashed: true
        }));
        // unlocked, nothing on it: still a branch, still shown
        bs[2].lock = None;
        let w = BTreeSet::new();
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert!(matches!(
            &g.rows[0].kind,
            RowKind::Work {
                started: true,
                mine: false,
                lock: None,
                ..
            }
        ));
    }

    #[test]
    fn a_branch_deletes_only_with_nothing_started_from_or_released() {
        let (mut vs, mut bs) = item();
        let me = user("Ada");
        let ok = |vs: &[Version], bs: &[Branch]| deletable(vs, bs, bs[1].id, Some(me.id));
        // "other": v5, nothing started from it
        assert_eq!(ok(&vs, &bs), Ok(1));
        // the first: "other" was started from its v2
        assert_eq!(
            deletable(&vs, &bs, bs[0].id, Some(me.id)),
            Err(cad_words::Text::verbatim("other was started from first"))
        );
        // locked: by someone else, or by the user elsewhere
        let other = bs[1].id;
        let lock = |u: &UserRef| Lock {
            branch: other,
            user: u.clone(),
            device: DeviceRef {
                id: DeviceId::new(),
                name: "Desktop".into(),
            },
            taken_at: 1,
        };
        bs[1].lock = Some(lock(&user("Chloe")));
        assert_eq!(
            ok(&vs, &bs),
            Err(cad_words::Text::verbatim("Chloe has other locked"))
        );
        // the user's own, from whichever of their computers
        bs[1].lock = Some(lock(&me));
        assert_eq!(ok(&vs, &bs), Ok(1));
        bs[1].lock = None;
        // waiting for review, or released
        vs[4].in_review = Some(ReleaseId::new());
        assert_eq!(
            ok(&vs, &bs),
            Err(cad_words::Text::verbatim(
                "v5 of other is waiting for review"
            ))
        );
        vs[4].in_review = None;
        release(&mut vs[4], Level::Prototype, "P1");
        assert_eq!(
            ok(&vs, &bs),
            Err(cad_words::Text::verbatim(
                "v5 of other is released as P1, and a release cannot be deleted"
            ))
        );
        // the only branch
        let one = [bs[0].clone()];
        assert_eq!(
            deletable(&vs, &one, one[0].id, Some(me.id)),
            Err(cad_words::Text::verbatim("first is the item's only branch"))
        );
    }

    #[test]
    fn only_a_branch_and_where_it_came_from_show() {
        // first: v1-v4 (A on v3); other from v2: v5; a third from v5: v6; a
        // fourth from v1: v7 (B)
        let (mut vs, mut bs) = item();
        let (b3, b4) = (BranchId::new(), BranchId::new());
        let v6 = version(6, b3, Some(vs[4].id));
        let mut v7 = version(7, b4, Some(vs[0].id));
        release(&mut v7, Level::Production, "B");
        for (id, from, head) in [(b3, vs[4].id, v6.id), (b4, vs[0].id, v7.id)] {
            bs.push(Branch {
                id,
                item: vs[0].item,
                name: "more".into(),
                from: Some(from),
                head,
                lock: None,
            });
        }
        vs.extend([v6, v7]);
        assert_eq!(
            lineage(&bs, &vs, b3),
            [bs[0].id, bs[1].id, b3].into_iter().collect()
        );
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let mut i = input(&vs, &bs, &w, &u, Versions::All, Others::Folded);
        i.only = Some(b3);
        let g = layout(&i);
        // the fourth's v7 gone, and in the Releases view its B; the third
        // goes straight on in other's lane, other having nothing after v5
        assert_eq!(
            numbers(&g),
            ["v6@1", "v5@1", "v4@0", "v3@0", "v2@0", "v1@0"]
        );
        assert_eq!(g.lanes, 2);
        i.mode = Versions::Releases;
        assert_eq!(numbers(&layout(&i)), ["release A"]);
        // a branch that is gone: everything, seven versions
        i.mode = Versions::All;
        i.only = Some(BranchId::new());
        assert_eq!(layout(&i).rows.len(), 7);
    }

    /// A branch with versions `numbers` from `from`, its head its newest.
    fn branch_of(vs: &mut Vec<Version>, from: VersionId, name: &str, numbers: &[u32]) -> Branch {
        let id = BranchId::new();
        let mut head = from;
        for &n in numbers {
            let v = version(n, id, Some(head));
            head = v.id;
            vs.push(v);
        }
        Branch {
            id,
            item: vs[0].item,
            name: name.into(),
            from: Some(from),
            head,
            lock: None,
        }
    }

    fn first_branch(vs: &mut Vec<Version>, numbers: &[u32]) -> Branch {
        let id = BranchId::new();
        let mut head = None;
        for &n in numbers {
            let v = version(n, id, head);
            head = Some(v.id);
            vs.push(v);
        }
        Branch {
            id,
            item: ItemId(uuid::Uuid::nil()),
            name: "first".into(),
            from: None,
            head: head.unwrap(),
            lock: None,
        }
    }

    fn version_id(vs: &[Version], n: u32) -> VersionId {
        vs.iter().find(|v| v.number == n).unwrap().id
    }

    fn forks(g: &Graph) -> usize {
        g.edges
            .iter()
            .filter(|e| matches!(e, Edge::Fork { .. }))
            .count()
    }

    /// A branch from the first branch's latest version, nothing else
    /// committed on the first since, goes straight on in its lane, as git
    /// draws it; each branch's name is on its latest version.
    #[test]
    fn a_branch_goes_straight_on_where_nothing_else_runs() {
        let mut vs = vec![];
        let first = first_branch(&mut vs, &[1, 2]);
        let v2 = version_id(&vs, 2);
        let next = branch_of(&mut vs, v2, "next", &[3, 4]);
        let bs = vec![first.clone(), next.clone()];
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["v4@0", "v3@0", "v2@0", "v1@0"]);
        assert_eq!(g.lanes, 1);
        assert_eq!(forks(&g), 0);
        // one line through all four
        assert_eq!(
            g.edges,
            [Edge::Straight {
                lane: 0,
                a: 0,
                b: 3,
                dashed: false
            }]
        );
        let heads: Vec<Option<BranchId>> = g
            .rows
            .iter()
            .map(|r| match r.kind {
                RowKind::Version { head_of, .. } => head_of,
                _ => None,
            })
            .collect();
        assert_eq!(heads, [Some(next.id), None, Some(first.id), None]);
        // work on next, the user's here: dashed straight up from v4
        let w: BTreeSet<BranchId> = [next.id].into();
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["work@0", "v4@0", "v3@0", "v2@0", "v1@0"]);
        assert!(g.edges.contains(&Edge::Straight {
            lane: 0,
            a: 0,
            b: 1,
            dashed: true
        }));
        assert_eq!(forks(&g), 0);
    }

    /// Something else running above where a branch began puts it in a lane
    /// of its own: versions committed after it on the branch it came from,
    /// work on that branch, or another branch from the same version first.
    #[test]
    fn a_branch_takes_a_lane_of_its_own_beside_another() {
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        // the first carried on past v2 (v5) after next began from it
        let mut vs = vec![];
        let mut first = first_branch(&mut vs, &[1, 2]);
        let v2 = version_id(&vs, 2);
        let next = branch_of(&mut vs, v2, "next", &[3, 4]);
        let v5 = version(5, first.id, Some(v2));
        first.head = v5.id;
        vs.push(v5);
        let bs = vec![first.clone(), next.clone()];
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["v5@0", "v4@1", "v3@1", "v2@0", "v1@0"]);
        assert!(g.edges.contains(&Edge::Fork {
            from_row: 3,
            from_lane: 0,
            row: 2,
            lane: 1,
            dashed: false
        }));
        // two branches from v2, nothing after it on the first: the first
        // begun goes straight on, the other curves out
        let mut vs = vec![];
        let first = first_branch(&mut vs, &[1, 2]);
        let v2 = version_id(&vs, 2);
        let a = branch_of(&mut vs, v2, "a", &[3]);
        let b = branch_of(&mut vs, v2, "b", &[4]);
        let bs = vec![first.clone(), b, a];
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["v4@1", "v3@0", "v2@0", "v1@0"]);
        assert_eq!(forks(&g), 1);
        // someone's work on the first, locked at v2: next beside it
        let mut vs = vec![];
        let mut first = first_branch(&mut vs, &[1, 2]);
        let v2 = version_id(&vs, 2);
        let next = branch_of(&mut vs, v2, "next", &[3]);
        first.lock = Some(Lock {
            branch: first.id,
            user: user("Chloe"),
            device: DeviceRef {
                id: DeviceId::new(),
                name: "x".into(),
            },
            taken_at: 9,
        });
        let bs = vec![first, next];
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["work@0", "v3@1", "v2@0", "v1@0"]);
        assert_eq!(g.lanes, 2);
    }

    /// A branch just started from a branch's latest version, nothing on
    /// either since, is dashed straight up from it.
    #[test]
    fn a_branch_just_started_from_a_head_goes_straight_on() {
        let mut vs = vec![];
        let first = first_branch(&mut vs, &[1, 2]);
        let v2 = version_id(&vs, 2);
        let new = branch_of(&mut vs, v2, "longer-flange", &[]);
        let bs = vec![first, new];
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(numbers(&g), ["work@0", "v2@0", "v1@0"]);
        assert!(g.edges.contains(&Edge::Straight {
            lane: 0,
            a: 0,
            b: 1,
            dashed: true
        }));
        assert_eq!(g.lanes, 1);
    }

    #[test]
    fn the_oldest_fold_away_past_the_newest_ten() {
        let b = BranchId::new();
        let mut vs = vec![];
        let mut parent = None;
        for n in 1..=14 {
            let v = version(n, b, parent);
            parent = Some(v.id);
            vs.push(v);
        }
        let bs = vec![Branch {
            id: b,
            item: vs[0].item,
            name: "first".into(),
            from: None,
            head: vs[13].id,
            lock: None,
        }];
        let (w, u) = (BTreeSet::new(), BTreeSet::new());
        let g = layout(&input(&vs, &bs, &w, &u, Versions::All, Others::Folded));
        assert_eq!(g.rows.len(), 11);
        assert_eq!(numbers(&g)[10], "v1-v4");
    }
}
