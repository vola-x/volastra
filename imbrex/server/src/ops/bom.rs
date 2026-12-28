//! An assembly's bill of materials, from the references
//! every version keeps as rows (`version_refs`, and a release's frozen
//! `release_uses`), never from a file. It is
//! worked out when asked rather than kept: a line that follows main or a
//! branch would make a kept one stale at the next release of any line.
//!
//! Components only: a drawing's models are not lines. Each line's children
//! follow it, sorted by title; a part has none. Each set of an algorithmic
//! part's arguments an assembly uses is a line of its own, with its own part
//! number and quantity, read from the
//! manifest of the version that uses it; so is each configuration of an item. What the assembly's default configuration suppresses is no
//! line, and not counted. A virtual part, kept in its assembly's file and no
//! item, is a line as that assembly's manifest says it, a virtual
//! sub-assembly's items under it.
//!
//! As the assembly would open, a sub-assembly pinned or followed by main holds
//! what it was released with, or committed with where it was never released, as
//! the app opens it: only what is followed by a
//! branch goes on following.
//!
//! It is read a depth at a time, every assembly of a depth in one query and
//! each assembly version once however often it is used, then exploded in
//! memory: a deep assembly costs a query per level, not per occurrence
//! (`tests/scale.rs` holds it to its budget).

use crate::AppState;
use crate::auth::Caller;
use crate::db::ms;
use crate::error::{Failure, Result};
use crate::ops::items::{item_ctx, parse_kind};
use pdm_protocol::{
    Bom, BomConfiguration, BomLine, BomQuery, BomSet, BomVersions, ItemConfiguration, ItemId,
    ItemKind, Level, ReleaseId, Revision, UsedConfiguration, UsedSet, VersionId, VirtualPart,
};
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// How deep assemblies nest at most: deeper is a cycle or a mistake, and
/// the walk stops there.
const DEPTH_MAX: u32 = 32;

/// One line found, before its details are read.
struct Found {
    depth: u32,
    qty: u32,
    item: Uuid,
    kind: ItemKind,
    version: Uuid,
    /// As [`Child::was`].
    was: bool,
    /// The set of an algorithmic part's arguments it is.
    set: Option<UsedSet>,
    /// The configuration of the item it is.
    configuration: Option<u64>,
    /// A virtual part: `item` and `version` are the assembly's it is in.
    kept: Option<VirtualPart>,
}

pub async fn bom(s: &AppState, caller: &Caller, p: BomQuery) -> Result<Bom> {
    let mut c = s.pool.acquire().await?;
    let root: Option<(Uuid, i32)> =
        sqlx::query_as("select item_id, number from versions where id = $1")
            .bind(p.version.0)
            .fetch_optional(&mut *c)
            .await?;
    let Some((root_item, number)) = root else {
        return Err(Failure::not_found("That version does not exist"));
    };
    item_ctx(&mut c, caller, ItemId(root_item)).await?;
    if p.versions == BomVersions::Released
        && release_of(&mut c, root_item, p.version.0).await?.is_none()
    {
        return Err(Failure::invalid(format!("v{number} was never released")));
    }
    // what each assembly version holds, a depth at a time: one query for
    // all of a depth's assemblies not read yet, so a sub-assembly used in
    // many places is read once and the walk costs a query per depth
    let mut held: HashMap<Read, Holds> = HashMap::new();
    let mut frontier: Vec<Read> = vec![(p.version.0, false)];
    for depth in 0..DEPTH_MAX {
        if frontier.is_empty() {
            break;
        }
        // those read as they were apart from those that follow
        let (was, now): (Vec<Read>, Vec<Read>) = frontier.iter().partition(|v| v.1);
        let mut read = HashMap::new();
        for (of, versions) in [(now, p.versions), (was, BomVersions::Released)] {
            let ids: Vec<Uuid> = of.iter().map(|v| v.0).collect();
            if !ids.is_empty() {
                let holds = components(&mut c, versions, &ids).await?;
                read.extend(holds.into_iter().map(|(v, h)| ((v, of[0].1), h)));
            }
        }
        let mut next: Vec<Read> = Vec::new();
        for v in std::mem::take(&mut frontier) {
            let mut kids: Holds = read.remove(&v).unwrap_or_default();
            // all that is in one read as it was is as it was
            if v.1 {
                kids.as_it_was();
            }
            // their lines are at `depth`; walked when one deeper still fits
            if depth + 1 < DEPTH_MAX {
                next.extend(kids.assemblies.iter().filter(|v| !held.contains_key(v)));
            }
            held.insert(v, kids);
        }
        next.sort_unstable();
        next.dedup();
        next.retain(|v| !held.contains_key(v));
        frontier = next;
    }
    // depth first, each line before its own; a stack of what is still to
    // be written, nearest last
    let mut found: Vec<Found> = Vec::new();
    let mut todo: Vec<(Found, &[Child])> = Vec::new();
    let mut path: Vec<Uuid> = vec![p.version.0];
    fn push<'a>(todo: &mut Vec<(Found, &'a [Child])>, of: &'a [Child], depth: u32) {
        // backwards: the stack gives them back first by title
        for k in of.iter().rev() {
            let one = Found {
                depth,
                qty: k.qty,
                item: k.item,
                kind: k.kind,
                version: k.version,
                was: k.was,
                set: k.set.clone(),
                configuration: k.configuration,
                kept: k.kept.clone(),
            };
            todo.push((one, &k.inside));
        }
    }
    let of = |v: &Read| held.get(v).map_or(&[][..], |h| &h.lines);
    push(&mut todo, of(&(p.version.0, false)), 0);
    while let Some((f, inside)) = todo.pop() {
        // the versions above this line (a cycle is never walked twice)
        path.truncate(f.depth as usize + 1);
        let deeper = f.kind == ItemKind::Assembly && f.depth + 1 < DEPTH_MAX;
        if deeper && f.kept.is_some() {
            // a virtual one: what its assembly says is in it
            path.push(f.version);
            push(&mut todo, inside, f.depth + 1);
        } else if deeper && !path.contains(&f.version) {
            path.push(f.version);
            push(&mut todo, of(&(f.version, f.was)), f.depth + 1);
        }
        found.push(f);
    }
    lines(&mut c, found).await
}

/// An assembly's version, and whether what it holds is what it was released
/// or committed with, rather than what its lines follow.
type Read = (Uuid, bool);

/// A component of an assembly's version, at the version `versions` says.
#[derive(Clone)]
struct Child {
    item: Uuid,
    version: Uuid,
    /// Pinned or followed by main, as the assembly opens now: what is in it
    /// is as it was.
    was: bool,
    qty: u32,
    kind: ItemKind,
    title: String,
    set: Option<UsedSet>,
    configuration: Option<u64>,
    /// A virtual part, and what is in a virtual sub-assembly.
    kept: Option<VirtualPart>,
    inside: Vec<Child>,
}

/// What an assembly's version holds.
#[derive(Default)]
struct Holds {
    lines: Vec<Child>,
    /// Every assembly it uses, those in its virtual sub-assemblies too: what
    /// the next depth reads.
    assemblies: Vec<Read>,
}

impl Holds {
    /// Everything in it read as it was.
    fn as_it_was(&mut self) {
        fn all(lines: &mut [Child]) {
            for l in lines {
                l.was = true;
                all(&mut l.inside);
            }
        }
        all(&mut self.lines);
        for v in &mut self.assemblies {
            v.1 = true;
        }
    }

    /// The virtual parts of `parent` (its item and version), each a line: a
    /// sub-assembly's items go under it, out of the lines they were counted
    /// in with the rest.
    fn keep(&mut self, parent: (Uuid, Uuid), parts: Vec<VirtualPart>) {
        for p in parts.into_iter().filter(|p| p.qty > 0) {
            let one = self.kept(parent, p, 1, 0);
            self.lines.push(one);
        }
        self.lines.retain(|l| l.qty > 0);
        self.lines.sort_by_cached_key(|l| l.title.to_lowercase());
    }

    /// `p` as a line, `times` of what it is in all told.
    fn kept(&mut self, parent: (Uuid, Uuid), mut p: VirtualPart, times: u32, depth: u32) -> Child {
        let times = times.saturating_mul(p.qty);
        let mut inside = Vec::new();
        for u in std::mem::take(&mut p.uses) {
            let is = |l: &&mut Child| {
                l.kept.is_none()
                    && l.item == u.item.0
                    && l.set.as_ref().map(|s| &s.key) == u.set.as_ref()
                    && l.configuration == u.configuration
            };
            let Some(l) = self.lines.iter_mut().find(is) else {
                continue;
            };
            l.qty = l.qty.saturating_sub(times.saturating_mul(u.qty));
            inside.push(Child {
                qty: u.qty,
                ..l.clone()
            });
        }
        for v in std::mem::take(&mut p.virtual_parts) {
            if v.qty > 0 && depth < DEPTH_MAX {
                inside.push(self.kept(parent, v, times, depth + 1));
            }
        }
        inside.sort_by_cached_key(|l| l.title.to_lowercase());
        Child {
            item: parent.0,
            version: parent.1,
            was: false,
            qty: p.qty,
            kind: p.kind,
            title: p.title.clone(),
            set: None,
            configuration: None,
            kept: Some(p),
            inside,
        }
    }
}

/// What a manifest's reference says of how an item is used, beside how many.
#[derive(Default, serde::Deserialize)]
struct Said {
    #[serde(default)]
    in_default: Option<u32>,
    #[serde(default)]
    sets: Vec<UsedSet>,
    #[serde(default)]
    configurations: Vec<UsedConfiguration>,
}

/// The components of each of `parents` (assembly versions), each's first
/// by title: as each line follows (main, a branch) or as committed; as
/// released, what the latest release of that version froze, and a version
/// never released its own references as committed.
async fn components(
    c: &mut PgConnection,
    versions: BomVersions,
    parents: &[Uuid],
) -> Result<HashMap<Uuid, Holds>> {
    // the ids joined as a set, never `= any($1)`: see `items::locks_of`
    const WANT: &str = "(select distinct id from unnest($1::uuid[]) as want (id)) want";
    let sql = match versions {
        BomVersions::Released => format!(
            "with frozen as (
                 select distinct on (rl.version_id) rl.version_id, rl.item_id, rl.release_id
                   from release_lines rl join {WANT} on want.id = rl.version_id
                   join releases r on r.id = rl.release_id
                  where r.state = 'released'
                  order by rl.version_id, r.decided_at desc nulls last)
             select f.version_id as parent, ru.uses_item as item,
                    ru.uses_version as version, ru.count, false as was
               from frozen f join release_uses ru
                 on ru.release_id = f.release_id and ru.item_id = f.item_id
              where ru.kind = 'component'
             union all
             select r.version_id, r.to_item, r.to_version, r.count, false
               from version_refs r join {WANT} on want.id = r.version_id
              where r.kind = 'component'
                and not exists (select 1 from frozen f where f.version_id = r.version_id)"
        ),
        // main is the latest Production release (`item_current`, 0010)
        BomVersions::Opens => format!(
            "select r.version_id as parent, r.to_item as item,
                    coalesce(case when r.follows_main
                                  then (select ic.main_version from item_current ic
                                         where ic.item_id = r.to_item)
                                  when r.follows is not null
                                  then (select b.head_id from branches b
                                         where b.id = r.follows and b.deleted_at is null)
                             end, r.to_version) as version,
                    r.count, r.follows is null as was
               from version_refs r join {WANT} on want.id = r.version_id
              where r.kind = 'component'"
        ),
        BomVersions::Committed => format!(
            "select r.version_id as parent, r.to_item as item, r.to_version as version, r.count,
                    false as was
               from version_refs r join {WANT} on want.id = r.version_id
              where r.kind = 'component'"
        ),
    };
    let rows: Vec<(Uuid, Uuid, Uuid, i32, bool, String, String)> = sqlx::query_as(&format!(
        "select x.parent, x.item, x.version, x.count, x.was, i.kind, v.title from ({sql}) x
           join versions v on v.id = x.version join items i on i.id = x.item
          order by x.parent, lower(v.title), x.item"
    ))
    .bind(parents)
    .fetch_all(&mut *c)
    .await?;
    let mut said = said_of_uses(c, parents).await?;
    let mut out: HashMap<Uuid, Holds> = HashMap::new();
    for (parent, item, version, count, was, kind, title) in rows {
        let kind = parse_kind(&kind)?;
        let holds = out.entry(parent).or_default();
        let of = &mut holds.lines;
        let said = said.remove(&(parent, item)).unwrap_or_default();
        // every one of them suppressed
        if said.in_default == Some(0) {
            continue;
        }
        let mut rest = said.in_default.unwrap_or(count.max(0) as u32);
        let sets = said.sets.into_iter().map(|s| (s.listed(), Some(s), None));
        let configurations = said.configurations.into_iter();
        let configurations = configurations.map(|u| (u.listed(), None, Some(u.id)));
        for (qty, set, configuration) in sets.chain(configurations).filter(|u| u.0 > 0) {
            rest = rest.saturating_sub(qty);
            of.push(Child {
                item,
                version,
                was,
                qty,
                kind,
                title: title.clone(),
                set,
                configuration,
                kept: None,
                inside: vec![],
            });
        }
        // the item itself: all of them where it has neither, else those its
        // commit did not say it of
        if rest > 0 || of.last().is_none_or(|k| k.item != item) {
            of.push(Child {
                item,
                version,
                was,
                qty: rest,
                kind,
                title,
                set: None,
                configuration: None,
                kept: None,
                inside: vec![],
            });
        }
        if kind == ItemKind::Assembly {
            holds.assemblies.push((version, was));
        }
    }
    for (parent, item, Jsonb(parts)) in virtual_parts(c, parents).await? {
        out.entry(parent).or_default().keep((item, parent), parts);
    }
    Ok(out)
}

/// The virtual parts of those of `parents` that keep any, by the parent and
/// its item.
async fn virtual_parts(
    c: &mut PgConnection,
    parents: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, Jsonb<Vec<VirtualPart>>)>> {
    Ok(sqlx::query_as(
        "select v.id, v.item_id, v.manifest -> 'virtual_parts' from versions v
           join (select distinct id from unnest($1::uuid[]) as want (id)) want on want.id = v.id
          where v.manifest -> 'virtual_parts' is not null",
    )
    .bind(parents)
    .fetch_all(&mut *c)
    .await?)
}

/// What the manifests of `parents` say of the items each uses, by the parent
/// and the item, an algorithmic part's sets in part number order: one query
/// for all of a depth's, as the components are read.
async fn said_of_uses(
    c: &mut PgConnection,
    parents: &[Uuid],
) -> Result<HashMap<(Uuid, Uuid), Said>> {
    let rows: Vec<(Uuid, Uuid, Jsonb<Said>)> = sqlx::query_as(
        "select v.id, (r ->> 'item')::uuid, r
           from versions v
           join (select distinct id from unnest($1::uuid[]) as want (id)) want on want.id = v.id
          cross join lateral jsonb_array_elements(
                coalesce(v.manifest -> 'references', '[]'::jsonb)) r
          where r ->> 'kind' = 'component'
            and (r -> 'sets' is not null or r -> 'configurations' is not null
                 or r -> 'in_default' is not null)",
    )
    .bind(parents)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(parent, item, Jsonb(mut said))| {
            said.sets.sort_by(|a, b| {
                (&a.part_number, &a.label, &a.key).cmp(&(&b.part_number, &b.label, &b.key))
            });
            ((parent, item), said)
        })
        .collect())
}

/// The release that released `version` of `item` and froze what it used,
/// the latest if it was in several; none when it was never released.
async fn release_of(c: &mut PgConnection, item: Uuid, version: Uuid) -> Result<Option<ReleaseId>> {
    let r: Option<Uuid> = sqlx::query_scalar(
        "select rl.release_id from release_lines rl join releases r on r.id = rl.release_id
          where rl.item_id = $1 and rl.version_id = $2 and r.state = 'released'
          order by r.decided_at desc nulls last limit 1",
    )
    .bind(item)
    .bind(version)
    .fetch_optional(&mut *c)
    .await?;
    Ok(r.map(ReleaseId))
}

#[derive(sqlx::FromRow)]
struct VersionDetails {
    id: Uuid,
    number: i32,
    title: String,
    part_number: Option<String>,
    properties: Jsonb<BTreeMap<String, String>>,
    mass_kg: Option<f64>,
    weighed: Option<String>,
    configurations: Option<Jsonb<Vec<ItemConfiguration>>>,
}

#[derive(sqlx::FromRow)]
struct RevisionRow {
    item_id: Uuid,
    level: String,
    label: String,
    version_id: Uuid,
    release_id: Uuid,
    at: i64,
    obsolete: bool,
    number: i32,
}

impl RevisionRow {
    fn revision(&self) -> Result<Revision> {
        Ok(Revision {
            item: ItemId(self.item_id),
            level: Level::parse(&self.level).ok_or_else(|| {
                Failure::internal("The server could not read a saved release level")
            })?,
            label: self.label.clone(),
            version: VersionId(self.version_id),
            release: ReleaseId(self.release_id),
            at: self.at,
            obsolete: self.obsolete,
        })
    }
}

/// The lines with what each version says of itself, its own revision and
/// main where main is newer.
async fn lines(c: &mut PgConnection, found: Vec<Found>) -> Result<Bom> {
    let versions: Vec<Uuid> = found.iter().map(|f| f.version).collect();
    let items: Vec<Uuid> = found.iter().map(|f| f.item).collect();
    let details: Vec<VersionDetails> = sqlx::query_as(
        "select v.id, v.number, v.title, v.part_number, v.properties,
                (v.manifest ->> 'mass_kg')::float8 as mass_kg,
                v.manifest ->> 'weighed' as weighed,
                v.manifest -> 'configurations' as configurations
           from versions v where v.id = any($1)",
    )
    .bind(&versions)
    .fetch_all(&mut *c)
    .await?;
    let details: HashMap<Uuid, VersionDetails> = details.into_iter().map(|d| (d.id, d)).collect();
    let revision_cols = format!(
        "r.item_id, r.level, r.label, r.version_id, r.release_id, {} as at,
         exists (select 1 from obsoletions o where o.item_id = r.item_id
                  and o.level = r.level and o.label = r.label) as obsolete,
         v.number",
        ms("r.at")
    );
    // each version's own, the highest level first
    let own: Vec<RevisionRow> = sqlx::query_as(&format!(
        "select {revision_cols} from revisions r join versions v on v.id = r.version_id
          where r.version_id = any($1)
          order by r.version_id, r.level = 'production' desc, r.at desc"
    ))
    .bind(&versions)
    .fetch_all(&mut *c)
    .await?;
    let mut own_of: HashMap<Uuid, &RevisionRow> = HashMap::new();
    for r in &own {
        own_of.entry(r.version_id).or_insert(r);
    }
    // each item's main: its latest Production release
    let mains: Vec<RevisionRow> = sqlx::query_as(&format!(
        "select distinct on (r.item_id) {revision_cols}
           from revisions r join versions v on v.id = r.version_id
          where r.item_id = any($1) and r.level = 'production'
          order by r.item_id, r.at desc"
    ))
    .bind(&items)
    .fetch_all(&mut *c)
    .await?;
    let main_of: HashMap<Uuid, &RevisionRow> = mains.iter().map(|r| (r.item_id, r)).collect();
    let mut out = Vec::with_capacity(found.len());
    for f in found {
        let Some(d) = details.get(&f.version) else {
            return Err(Failure::internal(
                "The server could not read a saved version",
            ));
        };
        if let Some(v) = f.kept {
            out.push(BomLine {
                depth: f.depth,
                qty: f.qty,
                item: ItemId(f.item),
                kind: f.kind,
                version: VersionId(f.version),
                number: d.number.max(0) as u32,
                title: v.title,
                part_number: v.part_number,
                set: None,
                configuration: None,
                virtual_part: Some(v.key),
                revision: None,
                newer: None,
                mass_kg: v.mass_kg,
                properties: v.properties,
            });
            continue;
        }
        let newer = match main_of.get(&f.item) {
            Some(m) if m.number > d.number => Some(m.revision()?),
            _ => None,
        };
        // a set's number is its own; the version's mass is of the arguments
        // that showed as it was committed, and its description the part's
        let mut properties = d.properties.0.clone();
        let listed = d.configurations.as_ref().map_or(&[][..], |c| &c.0);
        let of = |id| listed.iter().find(|c| c.id == id);
        let configuration = f.configuration.and_then(of);
        let (part_number, mass_kg, set) = match (f.set, configuration) {
            // a configuration's own; the version's mass is that of the one
            // it says, a version from before taken for its default's
            (None, Some(c)) => {
                properties.extend(c.properties.clone());
                properties.extend(c.description.clone().map(|d| ("description".to_owned(), d)));
                let own = c.part_number.clone().or_else(|| d.part_number.clone());
                let weighed = match &d.weighed {
                    Some(id) => id.parse() == Ok(c.id),
                    None => c.default,
                };
                (own, d.mass_kg.filter(|_| weighed), None)
            }
            (None, None) => {
                let shown = pdm_protocol::number_shown(d.part_number.as_deref(), listed);
                (shown.map(str::to_owned), d.mass_kg, None)
            }
            (Some(s), _) => {
                properties.remove("description");
                let set = BomSet {
                    key: s.key,
                    label: s.label,
                };
                (s.part_number, None, Some(set))
            }
        };
        out.push(BomLine {
            depth: f.depth,
            qty: f.qty,
            item: ItemId(f.item),
            kind: f.kind,
            version: VersionId(f.version),
            number: d.number.max(0) as u32,
            title: d.title.clone(),
            part_number,
            set,
            configuration: configuration.map(|c| BomConfiguration {
                id: c.id,
                name: c.name.clone(),
            }),
            virtual_part: None,
            revision: own_of.get(&f.version).map(|r| r.revision()).transpose()?,
            newer,
            mass_kg,
            properties,
        });
    }
    Ok(Bom { lines: out })
}
