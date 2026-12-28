//! A part number belongs to one item in an organisation: which item holds a number, said where a
//! commit is made and what refuses a release. Each number a version gives is a row of
//! `part_numbers`, written with the version (`record`); whether a row holds its number is its
//! version's standing, read when asked (`holders`): the newest version of any live branch of its
//! item, the branch's own, a version a revision released, or a line of a release not yet decided.
//! Every branch's newest holds, not only the version the item is shown as: else a commit on a side
//! branch, shown as the newest, would let main's number go to another item, and deleting that
//! branch would bring it back, two items giving it. So whatever an item can be shown as holds
//! already, and deleting a branch only lets numbers go. A branch just started from an older version
//! gives nothing until its first commit, which is refused if it gives a number another item took
//! since. A release outranks a version only held by a branch: an item that released a number keeps
//! it when another commits it afterwards, which is then the one refused; two items neither of which
//! released it wait for each other. An Add or a commit giving a number another item holds is
//! refused (`refuse_held`), so the first item to take a number keeps it, and so is one with no
//! number, or whose configurations or bodies share one (`refuse_unnumbered`). A release still
//! checks, as a store from before holds what it holds. Never a save refused.

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use pdm_protocol::methods::{HeldNumbers, NoParams};
use pdm_protocol::{
    DuplicateNumber, ItemId, Manifest, NumberHolder, VersionId, lifecycle::Problem, number_key,
};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Writes the numbers a version gives, in its commit's transaction: its own
/// and its configurations' and bodies' (`Manifest::numbers`), and each set of
/// an algorithmic part it uses, which that part holds.
pub async fn record(
    c: &mut PgConnection,
    org: Uuid,
    item: ItemId,
    version: VersionId,
    manifest: &Manifest,
) -> Result<()> {
    let mut rows: Vec<(Uuid, String, Option<String>, Option<String>)> = manifest
        .numbers()
        .into_iter()
        .map(|g| (item.0, g.number, g.configuration, g.body))
        .collect();
    for r in &manifest.references {
        for set in &r.sets {
            let Some(n) = set.part_number.as_deref().map(str::trim) else {
                continue;
            };
            if n.is_empty() {
                continue;
            }
            let label = (!set.label.is_empty()).then(|| set.label.clone());
            if !rows
                .iter()
                .any(|(i, k, _, _)| *i == r.item.0 && number_key(k) == number_key(n))
            {
                rows.push((r.item.0, n.to_owned(), label, None));
            }
        }
    }
    for (holder, number, configuration, body) in rows {
        sqlx::query(
            "insert into part_numbers (version_id, item_id, org_id, key, number,
                                       configuration, body)
             values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(version.0)
        .bind(holder)
        .bind(org)
        .bind(number_key(&number))
        .bind(&number)
        .bind(configuration)
        .bind(body)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// One item holding one number: where it gives it, and whether it is
/// released (or in a release not yet decided).
#[derive(Clone, Debug)]
struct Holding {
    key: String,
    holder: NumberHolder,
}

/// Who holds these numbers (`keys`, as `number_key` makes them) in the
/// organisation, each item once per number: released where any version of
/// it that gives the number is. `keys` empty: every number held.
///
/// Each row's standing is worked out once, by its version, through an index
/// each (`branches_head`, `revisions_version`,
/// `release_lines_version`), and the numbers asked for are found by
/// `part_numbers_key`, never every number of the organisation read to
/// answer for a few.
async fn holders(c: &mut PgConnection, org: Uuid, keys: &[String]) -> Result<Vec<Holding>> {
    type Row = (
        String,
        String,
        Uuid,
        String,
        Option<String>,
        Option<String>,
        bool,
    );
    // the keys asked for by the index; all of them for `duplicates`
    let which = if keys.is_empty() {
        ""
    } else {
        "and pn.key = any($2)"
    };
    let sql = format!(
        "select pn.key, pn.number, pn.item_id, ic.title, pn.configuration, pn.body,
                st.released
           from part_numbers pn
           join item_current ic on ic.item_id = pn.item_id
          cross join lateral (
                select exists (select 1 from revisions r where r.version_id = pn.version_id)
                       or exists (select 1 from release_lines rl
                                    join releases rr on rr.id = rl.release_id
                                   where rl.version_id = pn.version_id
                                     and rr.state in ('in_review', 'baking')) as released,
                       exists (select 1 from branches b
                                where b.head_id = pn.version_id and b.deleted_at is null
                                  and b.head_id is distinct from b.from_version) as head
               ) st
          where pn.org_id = $1 {which}
            and (st.released or st.head)
          order by pn.key, st.released desc, lower(ic.title)"
    );
    let mut q = sqlx::query_as::<_, Row>(&sql).bind(org);
    if !keys.is_empty() {
        q = q.bind(keys);
    }
    let rows: Vec<Row> = q.fetch_all(&mut *c).await?;
    let mut out: Vec<Holding> = Vec::new();
    for (key, number, item, title, configuration, body, released) in rows {
        // released rows first: an item's released giving says where
        match out
            .iter_mut()
            .find(|h| h.key == key && h.holder.item.0 == item)
        {
            Some(h) => h.holder.released |= released,
            None => out.push(Holding {
                key,
                holder: NumberHolder {
                    number,
                    item: ItemId(item),
                    title,
                    configuration,
                    body,
                    released,
                },
            }),
        }
    }
    Ok(out)
}

/// The holders of `keys` that stand in `item`'s way: every other item but
/// one whose newest version alone gives a number `item` released itself.
fn in_the_way(all: &[Holding], item: Option<ItemId>, keys: &[String]) -> Vec<NumberHolder> {
    all.iter()
        .filter(|h| keys.contains(&h.key) && Some(h.holder.item) != item)
        .filter(|h| {
            h.holder.released
                || !all
                    .iter()
                    .any(|m| m.key == h.key && Some(m.holder.item) == item && m.holder.released)
        })
        .map(|h| h.holder.clone())
        .collect()
}

/// `part_numbers.held`: the other items holding the numbers a document gives.
pub async fn held(s: &AppState, caller: &Caller, p: HeldNumbers) -> Result<Vec<NumberHolder>> {
    let mut keys: Vec<String> = p
        .numbers
        .iter()
        .map(|n| number_key(n))
        .filter(|k| !k.is_empty())
        .collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let mut c = s.pool.acquire().await?;
    let all = holders(&mut c, caller.org.0, &keys).await?;
    let mut held = in_the_way(&all, p.item, &keys);
    hide_unseen(&mut c, caller, &mut held).await?;
    Ok(held)
}

/// Holders in projects `caller` is not in, told as their number alone
/// (as `refuse_known` names no item the caller may not
/// see): their item, title, configuration and body left out, so a member
/// learns no names from a project they are not in. The app says the number
/// alone in any case; an admin sees every one.
pub async fn hide_unseen(
    c: &mut PgConnection,
    caller: &Caller,
    holders: &mut [NumberHolder],
) -> Result<()> {
    if caller.admin || holders.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = holders.iter().map(|h| h.item.0).collect();
    let seen: Vec<Uuid> = sqlx::query_scalar(
        "select i.id from items i
          where i.id = any($1)
            and exists (select 1 from memberships m
                         where m.project_id = i.project_id and m.user_id = $2)",
    )
    .bind(&ids)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    for h in holders.iter_mut().filter(|h| !seen.contains(&h.item.0)) {
        h.item = ItemId(Uuid::nil());
        h.title.clear();
        h.configuration = None;
        h.body = None;
    }
    Ok(())
}

/// `part_numbers.duplicates`: every number more than one item holds.
pub async fn duplicates(
    s: &AppState,
    caller: &Caller,
    _: NoParams,
) -> Result<Vec<DuplicateNumber>> {
    if !caller.admin {
        return Err(Failure::forbidden(
            "Only an admin can see the part numbers used by more than one item",
        ));
    }
    let mut c = s.pool.acquire().await?;
    let mut by_key: BTreeMap<String, DuplicateNumber> = BTreeMap::new();
    for h in holders(&mut c, caller.org.0, &[]).await? {
        let d = by_key.entry(h.key).or_insert_with(|| DuplicateNumber {
            number: h.holder.number.clone(),
            holders: vec![],
        });
        d.holders.push(h.holder);
    }
    Ok(by_key
        .into_values()
        .filter(|d| d.holders.len() > 1)
        .collect())
}

/// The part-number problems of each line of a release (`releases.plan` and
/// `releases.submit`): its numbers held by other items, the release's other
/// lines among them, and its configurations sharing one.
pub async fn problems(
    c: &mut PgConnection,
    org: Uuid,
    lines: &[(ItemId, VersionId, String)],
) -> Result<HashMap<ItemId, Vec<Problem>>> {
    let versions: Vec<Uuid> = lines.iter().map(|(_, v, _)| v.0).collect();
    // what each line's item gives in this release: its own version's, and
    // the sets of it the release's assemblies use
    let rows: Vec<(Uuid, String, String)> =
        sqlx::query_as("select item_id, key, number from part_numbers where version_id = any($1)")
            .bind(&versions)
            .fetch_all(&mut *c)
            .await?;
    let mut keys_of: HashMap<ItemId, Vec<String>> = HashMap::new();
    let mut said: HashMap<String, String> = HashMap::new();
    for (item, key, number) in rows {
        said.entry(key.clone()).or_insert(number);
        let ks = keys_of.entry(ItemId(item)).or_default();
        if !ks.contains(&key) {
            ks.push(key);
        }
    }
    let mut every: Vec<String> = keys_of.values().flatten().cloned().collect();
    every.sort();
    every.dedup();
    let all = if every.is_empty() {
        vec![]
    } else {
        holders(c, org, &every).await?
    };
    let mut out: HashMap<ItemId, Vec<Problem>> = HashMap::new();
    for (item, version, _) in lines {
        let mut problems = Vec::new();
        let keys = keys_of.get(item).cloned().unwrap_or_default();
        let mut held = in_the_way(&all, Some(*item), &keys);
        // two lines of this release giving one number: each in the other's
        // way, though neither holds it yet
        for (other, _, other_title) in lines.iter().filter(|(o, _, _)| o != item) {
            let Some(theirs) = keys_of.get(other) else {
                continue;
            };
            // a number this line's item released is its own: the other
            // line is the one in the way, as `in_the_way` has it
            let mine = |k: &String| {
                all.iter()
                    .any(|m| m.key == *k && m.holder.item == *item && m.holder.released)
            };
            for k in keys.iter().filter(|k| theirs.contains(k) && !mine(k)) {
                if !held
                    .iter()
                    .any(|h| h.item == *other && number_key(&h.number) == *k)
                {
                    held.push(NumberHolder {
                        number: said.get(k).cloned().unwrap_or_else(|| k.clone()),
                        item: *other,
                        title: other_title.clone(),
                        ..Default::default()
                    });
                }
            }
        }
        if !held.is_empty() {
            problems.push(Problem::NumberHeld { holders: held });
        }
        let manifest: Option<sqlx::types::Json<Manifest>> =
            sqlx::query_scalar("select manifest from versions where id = $1")
                .bind(version.0)
                .fetch_optional(&mut *c)
                .await?;
        let shared = manifest.map(|m| m.0.shared_numbers()).unwrap_or_default();
        if !shared.is_empty() {
            problems.push(Problem::ConfigurationsShareNumber { shared });
        }
        if !problems.is_empty() {
            out.insert(*item, problems);
        }
    }
    Ok(out)
}

/// Refuses a version whose part numbers are not each its own (PROTOCOL 20):
/// the item or one of its configurations with none, configurations sharing
/// one, or bodies of different shapes given one (`Manifest::numbers_refused`),
/// at an Add and at every commit, in the words the app says before it sends
/// anything. A number another item holds is `refuse_held`'s.
pub fn refuse_unnumbered(manifest: &Manifest) -> Result<()> {
    match manifest.numbers_refused(manifest.title.trim()) {
        Some(why) => Err(Failure::invalid(why)),
        None => Ok(()),
    }
}

/// Refuses a version whose part numbers another item holds: its own, its configurations' and bodies', and each set of an
/// algorithmic part it uses, which that part holds. Takes the organisation's
/// turn first, as a release does, so of two commits giving one number at
/// once the second sees the first's and is refused. `added`: an item's first
/// version. The sentence alone: the app's word for what was not
/// added or committed names the item.
pub async fn refuse_held(
    c: &mut PgConnection,
    org: Uuid,
    item: ItemId,
    manifest: &Manifest,
) -> Result<()> {
    let mut own: Vec<String> = manifest
        .numbers()
        .iter()
        .map(|g| number_key(&g.number))
        .filter(|k| !k.is_empty())
        .collect();
    own.sort();
    own.dedup();
    let sets: Vec<(ItemId, String)> = manifest
        .references
        .iter()
        .flat_map(|r| {
            r.sets
                .iter()
                .filter_map(|s| s.part_number.as_deref())
                .map(|n| (r.item, number_key(n)))
        })
        .filter(|(_, k)| !k.is_empty())
        .collect();
    if own.is_empty() && sets.is_empty() {
        return Ok(());
    }
    sqlx::query("select pg_advisory_xact_lock(hashtext('pdm_part_numbers'), hashtext($1))")
        .bind(org.to_string())
        .execute(&mut *c)
        .await?;
    let mut every: Vec<String> = own
        .iter()
        .chain(sets.iter().map(|(_, k)| k))
        .cloned()
        .collect();
    every.sort();
    every.dedup();
    let all = holders(c, org, &every).await?;
    let mut held = in_the_way(&all, Some(item), &own);
    for (of, k) in &sets {
        held.extend(in_the_way(&all, Some(*of), std::slice::from_ref(k)));
    }
    let numbers: Vec<&str> = held.iter().map(|h| h.number.as_str()).collect();
    match held_words(&numbers) {
        Some(why) => {
            let mut why = why.chars();
            let first = why.next().map(|c| c.to_uppercase().collect::<String>());
            Err(Failure::invalid(format!(
                "{}{}",
                first.unwrap_or_default(),
                why.as_str()
            )))
        }
        None => Ok(()),
    }
}

/// What is said of a number another item holds, each number once: "part number 'BR-220' already exists within
/// Imbrex. It must be unique."
fn held_words(numbers: &[&str]) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut said: Vec<&str> = Vec::new();
    for n in numbers {
        let k = number_key(n);
        if !seen.contains(&k) {
            seen.push(k);
            said.push(n);
        }
    }
    let first = said.first()?;
    let pdm = cad_brand::PDM;
    Some(if said.len() > 1 {
        format!(
            "part numbers '{first}' and {} more already exist within {pdm}. They must be unique.",
            said.len() - 1
        )
    } else {
        format!("part number '{first}' already exists within {pdm}. It must be unique.")
    })
}

/// What a refusal says of a line's part-number problem: "TB-1 is Bracket's
/// part number", "2 configurations of Bracket share BR-1".
pub fn refused(title: &str, p: &Problem) -> Option<String> {
    match p {
        Problem::NumberHeld { holders } => {
            let numbers: Vec<&str> = holders.iter().map(|h| h.number.as_str()).collect();
            Some(format!(
                "{title} cannot be released yet. {}",
                held_words(&numbers)?
            ))
        }
        Problem::ConfigurationsShareNumber { shared } => {
            let s = shared.first()?;
            Some(format!(
                "{title} cannot be released yet, because {} configurations share the part number {}",
                s.configurations.len(),
                s.number
            ))
        }
        _ => None,
    }
}
