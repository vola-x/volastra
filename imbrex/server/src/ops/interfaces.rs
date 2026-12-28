//! Copies parts have of other parts' sketches, planes, axes and points: a part with one is committed
//! only where a version of the other part has the item as the copy is, and
//! released only with that part, or where it is released with the same.
//!
//! The server never reads a part: a version's manifest
//! says what the part offers, each item with a key (`Manifest::offers`), and
//! what it has copies of (`Manifest::interface_uses`), and two keys are
//! compared. Copies are not references: a part opens without the parts its
//! copies are from, so they have a table of their own (`version_interfaces`)
//! and no fetch, bill of materials or walk of what uses what reads it.

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use crate::ops::items::LIVE;
use pdm_protocol::methods::{CommittedItem, CommittedItems, CopiedItem};
use pdm_protocol::*;
use sqlx::PgConnection;
use sqlx::types::Json;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Most items one call asks about, and one version has copies of.
const MOST: usize = 1000;

/// What a version offers, as its manifest says.
async fn offers_of(c: &mut PgConnection, version: Uuid) -> Result<Vec<InterfaceOffer>> {
    let v: Option<Option<Json<Vec<InterfaceOffer>>>> =
        sqlx::query_scalar("select manifest -> 'offers' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?;
    Ok(v.flatten().map(|j| j.0).unwrap_or_default())
}

/// The newest version of `item`, on a branch not deleted, that has `of` as
/// it is.
async fn newest_with(
    c: &mut PgConnection,
    item: Uuid,
    configuration: Option<u64>,
    of: &InterfaceItem,
) -> Result<Option<(VersionId, u32)>> {
    // those listing the item so in any configuration, then the one asked for
    let listed = serde_json::json!([{ "items": [{ "id": of.id, "key": of.key }] }]);
    let rows: Vec<(Uuid, i32, Json<Vec<InterfaceOffer>>)> = sqlx::query_as(&format!(
        "select v.id, v.number, v.manifest -> 'offers' from versions v
          where v.item_id = $1 and v.manifest -> 'offers' @> $2 and {LIVE}
          order by v.number desc"
    ))
    .bind(item)
    .bind(Json(&listed))
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .find(|(_, _, o)| interface_state(&o.0, configuration, of) == InterfaceState::Same)
        .map(|(v, n, _)| (VersionId(v), n as u32)))
}

/// `interfaces.committed`: where each item a part has a copy of is in Imbrex.
pub async fn committed(
    s: &AppState,
    caller: &Caller,
    p: CommittedItems,
) -> Result<Vec<CommittedItem>> {
    if p.items.len() > MOST {
        return Err(Failure::invalid(format!(
            "You can send at most {MOST} items at a time"
        )));
    }
    let mut c = s.pool.acquire().await?;
    let mut out = Vec::with_capacity(p.items.len());
    for CopiedItem {
        item,
        uid,
        configuration,
        of,
    } in &p.items
    {
        let found: Option<Uuid> = match (item, uid) {
            (Some(i), _) => {
                sqlx::query_scalar(
                    "select i.id from items i join projects p on p.id = i.project_id
                      where i.id = $1 and p.org_id = $2",
                )
                .bind(i.0)
                .bind(caller.org.0)
                .fetch_optional(&mut *c)
                .await?
            }
            (None, Some(uid)) => {
                sqlx::query_scalar("select item_id from item_uids where org_id = $1 and uid = $2")
                    .bind(caller.org.0)
                    .bind(uid)
                    .fetch_optional(&mut *c)
                    .await?
            }
            (None, None) => None,
        };
        out.push(match found {
            Some(i) => CommittedItem {
                item: Some(ItemId(i)),
                version: newest_with(&mut c, i, *configuration, of).await?,
            },
            None => CommittedItem::default(),
        });
    }
    Ok(out)
}

/// Refuses a commit whose copies are of what no version named has: the other
/// part is committed first; and one that would leave two parts each building on
/// the other ([`uses_back`]).
pub async fn check(
    c: &mut PgConnection,
    caller: &Caller,
    item: ItemId,
    kind: ItemKind,
    m: &Manifest,
) -> Result<()> {
    if m.interface_uses.is_empty() {
        return Ok(());
    }
    if kind != ItemKind::Part {
        return Err(Failure::invalid(
            "Only a part can copy items from another part",
        ));
    }
    if m.interface_uses.len() > MOST {
        return Err(Failure::invalid(format!(
            "A part can copy at most {MOST} items from other parts"
        )));
    }
    // each version named, once
    let mut read: HashMap<Uuid, (String, Vec<InterfaceOffer>)> = HashMap::new();
    for u in &m.interface_uses {
        if u.item == item {
            return Err(Failure::invalid("A part cannot use its own interface"));
        }
        if let std::collections::hash_map::Entry::Vacant(e) = read.entry(u.version.0) {
            let row: Option<(String, Option<Json<Vec<InterfaceOffer>>>)> =
                sqlx::query_as(&format!(
                    "select v.title, v.manifest -> 'offers' from versions v
                       join items i on i.id = v.item_id
                       join projects p on p.id = i.project_id
                      where v.id = $1 and v.item_id = $2 and p.org_id = $3 and {LIVE}"
                ))
                .bind(u.version.0)
                .bind(u.item.0)
                .bind(caller.org.0)
                .fetch_optional(&mut *c)
                .await?;
            let Some((title, offers)) = row else {
                return Err(Failure::invalid(format!(
                    "This part copies {} from a version that has not been committed",
                    u.of.label
                )));
            };
            e.insert((title, offers.map(|o| o.0).unwrap_or_default()));
        }
        let (title, offers) = &read[&u.version.0];
        if interface_state(offers, u.configuration, &u.of) != InterfaceState::Same {
            return Err(Failure::invalid(format!(
                "Commit {title} first. None of its versions contain {} the way this part uses it.",
                u.of.label
            )));
        }
    }
    let used: Vec<Uuid> = read.keys().copied().collect();
    if let Some(title) = uses_back(c, caller, item, &used)
        .await?
        .and_then(|v| read.get(&v).map(|(title, _)| title))
    {
        return Err(Failure::invalid(format!(
            "{title} already uses this part's interface, so this part cannot use the interface of {title}. Use Break Link in one of them."
        )));
    }
    Ok(())
}

/// The first of the versions `used` of parts that use the part `item`,
/// directly or through others, as the newest version of its branch has it: the
/// version a copy is of may be from before the other part used this one.
///
/// Two such parts committed at once would each be read without the other, so
/// commits with copies take turns until each is written.
async fn uses_back(
    c: &mut PgConnection,
    caller: &Caller,
    item: ItemId,
    used: &[Uuid],
) -> Result<Option<Uuid>> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('pdm_interfaces'), hashtext($1))")
        .bind(caller.org.0.to_string())
        .execute(&mut *c)
        .await?;
    // union keeps each pair once, so a loop already there ends
    Ok(sqlx::query_scalar(
        "with recursive reached (root, item, head) as (
             select v.id, v.item_id, b.head_id
               from versions v join branches b on b.id = v.branch_id
              where v.id = any($1)
             union
             select reached.root, v.item_id, b.head_id
               from reached
               join version_interfaces r on r.version_id = reached.head
               join versions v on v.id = r.to_version
               join branches b on b.id = v.branch_id
         )
         select root from reached where item = $2 limit 1",
    )
    .bind(used)
    .bind(item.0)
    .fetch_optional(&mut *c)
    .await?)
}

/// Writes which versions a version's copies are of.
pub async fn record(c: &mut PgConnection, version: VersionId, uses: &[InterfaceUse]) -> Result<()> {
    let of: HashSet<(Uuid, Uuid)> = uses.iter().map(|u| (u.item.0, u.version.0)).collect();
    for (item, at) in of {
        sqlx::query(
            "insert into version_interfaces (version_id, to_item, to_version) values ($1, $2, $3)",
        )
        .bind(version.0)
        .bind(item)
        .bind(at)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// A version, on a branch not deleted, with a copy of an item from a version
/// of `branch`: its title and number.
pub async fn copied_from_branch(
    c: &mut PgConnection,
    branch: BranchId,
) -> Result<Option<(String, i32)>> {
    Ok(sqlx::query_as(&format!(
        "select v.title, v.number from version_interfaces r
           join versions v on v.id = r.version_id
          where r.to_version in (select id from versions where branch_id = $1) and {LIVE}
          order by v.number desc limit 1"
    ))
    .bind(branch.0)
    .fetch_optional(&mut *c)
    .await?)
}

/// Where-used's parts with copies of `item`'s items: branch heads, in the
/// projects the caller sees, each item with the version it is a copy of and
/// whether the newest version still has it so.
pub async fn used_by(c: &mut PgConnection, caller: &Caller, item: ItemId) -> Result<Vec<Use>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Uuid, String, Uuid, Uuid, Json<Vec<InterfaceUse>>)> = sqlx::query_as(
        "select v.item_id, v.title, b.id, v.id, v.manifest -> 'interface_uses'
           from versions v
           join branches b on b.head_id = v.id and b.deleted_at is null
           join items ui on ui.id = v.item_id
           join projects p on p.id = ui.project_id
          where v.id in (select version_id from version_interfaces where to_item = $1)
            and p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))
          order by lower(v.title), b.name",
    )
    .bind(item.0)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let numbers: HashMap<Uuid, i32> =
        sqlx::query_as::<_, (Uuid, i32)>("select id, number from versions where item_id = $1")
            .bind(item.0)
            .fetch_all(&mut *c)
            .await?
            .into_iter()
            .collect();
    let newest: Option<Uuid> = sqlx::query_scalar(&format!(
        "select v.id from versions v where v.item_id = $1 and {LIVE}
          order by v.number desc limit 1"
    ))
    .bind(item.0)
    .fetch_optional(&mut *c)
    .await?;
    let now = match newest {
        Some(v) => offers_of(c, v).await?,
        None => vec![],
    };
    Ok(rows
        .into_iter()
        .filter_map(|(user, title, branch, version, uses)| {
            let of: Vec<&InterfaceUse> = uses.0.iter().filter(|u| u.item == item).collect();
            let last = of
                .iter()
                .max_by_key(|u| numbers.get(&u.version.0).copied().unwrap_or(0))?;
            Some(Use {
                item: ItemId(user),
                kind: ItemKind::Part,
                title,
                branch: BranchId(branch),
                version: VersionId(version),
                reference: Reference {
                    item,
                    version: last.version,
                    follows: None,
                    kind: RefKind::Interface,
                    count: of.len() as u32,
                    in_default: None,
                    configurations: vec![],
                    sets: vec![],
                },
                interface: of
                    .iter()
                    .map(|u| UsedInterfaceItem {
                        label: u.of.label.clone(),
                        number: numbers.get(&u.version.0).copied().unwrap_or(0) as u32,
                        changed: interface_state(&now, u.configuration, &u.of)
                            != InterfaceState::Same,
                    })
                    .collect(),
            })
        })
        .collect())
}

/// Each version's copies, by the part they are from, of those that have any:
/// one read for all of a release's lines.
pub async fn copies_of(
    c: &mut PgConnection,
    versions: &[VersionId],
) -> Result<HashMap<VersionId, BTreeMap<ItemId, Vec<InterfaceUse>>>> {
    let ids: Vec<Uuid> = versions.iter().map(|v| v.0).collect();
    let rows: Vec<(Uuid, Json<Vec<InterfaceUse>>)> = sqlx::query_as(
        "select id, manifest -> 'interface_uses' from versions
          where id = any($1) and manifest -> 'interface_uses' is not null",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(v, uses)| {
            let mut by: BTreeMap<ItemId, Vec<InterfaceUse>> = BTreeMap::new();
            for u in uses.0 {
                by.entry(u.item).or_default().push(u);
            }
            (VersionId(v), by)
        })
        .collect())
}

/// The names of the copies `version` does not have as they are: changed,
/// then no longer offered. Both empty: it has them all.
pub async fn moved(
    c: &mut PgConnection,
    version: Uuid,
    uses: &[InterfaceUse],
) -> Result<(Vec<String>, Vec<String>)> {
    let offers = offers_of(c, version).await?;
    let named = |want: InterfaceState| {
        let mut out: Vec<String> = vec![];
        for u in uses {
            if interface_state(&offers, u.configuration, &u.of) == want
                && !out.contains(&u.of.label)
            {
                out.push(u.of.label.clone());
            }
        }
        out
    };
    Ok((named(InterfaceState::Changed), named(InterfaceState::Gone)))
}

/// Where a part that a release does not hold stands for the copies one of
/// the release's lines has of its items.
pub enum Stands {
    /// Its latest release at the level or above has them all.
    Released,
    /// This version goes with the release: its branch's newest, which has
    /// them all and is not released yet.
    Goes(VersionId),
    /// Neither has them: the names that changed, and those no longer offered.
    Moved(Vec<String>, Vec<String>),
}

pub async fn stands(
    c: &mut PgConnection,
    level: Level,
    item: ItemId,
    uses: &[InterfaceUse],
) -> Result<Stands> {
    let levels: Vec<&str> = [Level::Prototype, Level::Production]
        .into_iter()
        .filter(|l| *l >= level)
        .map(Level::as_str)
        .collect();
    let released: Option<Uuid> = sqlx::query_scalar(
        "select version_id from revisions where item_id = $1 and level = any($2)
          order by at desc limit 1",
    )
    .bind(item.0)
    .bind(&levels)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(v) = released
        && let (a, b) = moved(c, v, uses).await?
        && a.is_empty()
        && b.is_empty()
    {
        return Ok(Stands::Released);
    }
    // the newest version of the branch the newest copy is from
    let named: Vec<Uuid> = uses.iter().map(|u| u.version.0).collect();
    let head: Option<(Uuid, bool)> = sqlx::query_as(
        "select b.head_id,
                exists (select 1 from revisions r
                         where r.version_id = b.head_id and r.level = any($2))
           from versions v join branches b on b.id = v.branch_id
          where v.id = any($1) and b.head_id is not null
          order by v.number desc limit 1",
    )
    .bind(&named)
    .bind(&levels)
    .fetch_optional(&mut *c)
    .await?;
    let Some((head, was_released)) = head else {
        let all = uses.iter().map(|u| u.of.label.clone()).collect();
        return Ok(Stands::Moved(all, vec![]));
    };
    let (changed, gone) = moved(c, head, uses).await?;
    if !changed.is_empty() || !gone.is_empty() {
        return Ok(Stands::Moved(changed, gone));
    }
    if was_released {
        // an older release has them, and the latest does not
        let (changed, gone) = match released {
            Some(v) => moved(c, v, uses).await?,
            None => Default::default(),
        };
        return Ok(Stands::Moved(changed, gone));
    }
    Ok(Stands::Goes(VersionId(head)))
}

/// The parts not in a release (`beside` is) whose latest release has copies
/// of `item`'s items that `version`, about to be released at `level`, does
/// not have as they are. A part's latest release at the level or above
/// counts, else its latest below; one made obsolete never does.
pub async fn left_behind(
    c: &mut PgConnection,
    caller: &Caller,
    level: Level,
    item: ItemId,
    version: VersionId,
    beside: &[ItemId],
) -> Result<Vec<InterfaceUser>> {
    let levels: Vec<&str> = [Level::Prototype, Level::Production]
        .into_iter()
        .filter(|l| *l >= level)
        .map(Level::as_str)
        .collect();
    let beside: Vec<Uuid> = beside.iter().map(|i| i.0).collect();
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Uuid, String, String, bool, Option<Json<Vec<InterfaceUse>>>)> = sqlx::query_as(
        "select x.item_id, x.title, x.label, x.seen, x.uses from (
           select distinct on (r.item_id) r.item_id, v.id as version_id, v.title, r.label,
                  ($3 or exists (select 1 from memberships m
                                  where m.project_id = p.id and m.user_id = $4)) as seen,
                  v.manifest -> 'interface_uses' as uses
             from revisions r
             join versions v on v.id = r.version_id
             join items ui on ui.id = r.item_id
             join projects p on p.id = ui.project_id
            where p.org_id = $2 and r.item_id <> all($5)
              and r.item_id in (select uv.item_id from version_interfaces vi
                                  join versions uv on uv.id = vi.version_id
                                 where vi.to_item = $1)
              and not exists (select 1 from obsoletions o
                               where o.item_id = r.item_id and o.level = r.level
                                 and o.label = r.label)
            order by r.item_id, (r.level = any($6)) desc, r.at desc) x
          where exists (select 1 from version_interfaces vi
                         where vi.version_id = x.version_id and vi.to_item = $1)
          order by lower(x.title), x.item_id",
    )
    .bind(item.0)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .bind(&beside)
    .bind(&levels)
    .fetch_all(&mut *c)
    .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let offers = offers_of(c, version.0).await?;
    let mut out = vec![];
    for (user, title, revision, seen, uses) in rows {
        let mut items: Vec<String> = vec![];
        for u in uses.map(|j| j.0).unwrap_or_default() {
            if u.item == item
                && interface_state(&offers, u.configuration, &u.of) != InterfaceState::Same
                && !items.contains(&u.of.label)
            {
                items.push(u.of.label);
            }
        }
        if items.is_empty() {
            continue;
        }
        out.push(match seen {
            true => InterfaceUser {
                item: ItemId(user),
                title,
                revision,
                items,
            },
            false => InterfaceUser {
                item: ItemId(Uuid::nil()),
                title: String::new(),
                revision: String::new(),
                items: vec![],
            },
        });
    }
    Ok(out)
}

/// Why a release is refused for a line's copies: "Block has copies of
/// Bracket's Sketch2, which has changed since: …".
pub fn moved_said(user: &str, title: &str, changed: &[String], gone: &[String]) -> String {
    let (names, what) = match (changed, gone) {
        ([], g) => (g, "no longer shares"),
        (ch, _) => (ch, "has changed"),
    };
    format!(
        "{user} cannot be released yet, because {title} {what} {}. Update it in {user}, then commit.",
        names.join(", ")
    )
}
