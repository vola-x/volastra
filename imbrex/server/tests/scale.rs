//! The PDM at an organisation's size, held to its budgets (the performance
//! review): 20,000 generated items in four projects, three versions each,
//! a branch on every tenth, a lock on every fiftieth, a Production release
//! of every fifth; 1,000 bookmarks nested up to five deep with 20,000
//! links; and a three-level assembly whose shared sub-assemblies explode
//! to 3,320 lines. Made in SQL in a few statements, then read through the
//! API as the app reads it.
//!
//! Each search runs a dozen times on the same server, and again on one
//! whose every plan is generic: Postgres switches a prepared statement to
//! its generic plan from the sixth run on a connection, which is where the
//! old lock lookup went quadratic (615 ms at this size). Run with
//! `--nocapture` to see the timings.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, ItemIds, ItemQuery, LIST_PAGE};
use pdm_protocol::*;
use sqlx::Executor;
use sqlx::postgres::PgPoolOptions;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use uuid::Uuid;

const ITEMS: i64 = 20_000;
const BOOKMARKS: i64 = 1_000;
/// The assembly's lines: 20 sub-assemblies, each of the same 15, each of
/// 10 parts.
const BOM_LINES: usize = 20 + 20 * 15 + 20 * 15 * 10;

// Budgets: about three to eight times what a laptop measured here in the
// tests' build (beside each), so a slow CI passes; the search's well under
// what the review measured before the fixes (a lock lookup of 615 ms on its
// own, once the plan went generic).
/// A search across all of it, its counts and its first 200: ≈ 190 ms for
/// no words (most of it sorting 20,000 titles), ≈ 90 ms for one word.
const SEARCH: Duration = Duration::from_millis(600);
/// A page of a project's list: ≈ 30 ms.
const PAGE: Duration = Duration::from_millis(150);
/// 500 items by id: ≈ 8 ms.
const SUMMARIES: Duration = Duration::from_millis(60);
/// The bill, walked and detailed: ≈ 50 ms as it opens, 20 as committed
/// (before: a query per assembly used, 321 here).
const BOM: Duration = Duration::from_millis(300);
/// Every bookmark with its links: ≈ 25 ms.
const BOOKMARK_LIST: Duration = Duration::from_millis(200);

/// The organisation, generated: the four projects, made through the API
/// and Bea an editor in each; everything else in SQL, in one transaction.
async fn generate(w: &World) -> Vec<ProjectId> {
    let mut projects = vec![w.project];
    for name in ["Pumps", "Valves", "Frames"] {
        let p = w
            .api
            .m::<m::AddProject>(&w.admin, NewProject { name: name.into() })
            .await;
        w.api
            .m::<m::SetRole>(
                &w.admin,
                SetRole {
                    project: p.id,
                    user: w.bea.me.user.id,
                    role: Role::Editor,
                },
            )
            .await;
        projects.push(p.id);
    }
    let ids: Vec<Uuid> = projects.iter().map(|p| p.0).collect();
    let user = w.bea.me.user.id.0;
    let device = w.bea.me.device.id.0;
    let manifest = serde_json::to_value(manifest("Generated")).unwrap();
    // ids from their numbers, so each statement names what another made
    let statements = [
        // items, their first branches, three versions each, the heads
        "insert into items (id, project_id, kind, created_by)
         select md5('i' || n)::uuid, ($1::uuid[])[1 + n % 4], 'part', $2
           from generate_series(1, $5::int8) n",
        "insert into branches (id, item_id, name, created_by)
         select md5('b' || n)::uuid, md5('i' || n)::uuid, 'first', $2
           from generate_series(1, $5::int8) n",
        "insert into versions (id, item_id, branch_id, number, parent_id, file_sha256,
                               file_size, title, part_number, properties, manifest,
                               created_by, created_at)
         select md5('v' || n || '.' || k)::uuid, md5('i' || n)::uuid, md5('b' || n)::uuid, k,
                case when k > 1 then md5('v' || n || '.' || (k - 1))::uuid end,
                sha256(convert_to('v' || n || '.' || k, 'UTF8')), 1000,
                (array['Bracket', 'Housing', 'Shaft', 'Impeller', 'Seal', 'Rotor', 'Bolt',
                       'Plate'])[1 + n % 8] || ' ' || n,
                'PN-' || n,
                jsonb_build_object('material', case when n % 3 = 0 then 'Steel'
                                                    else 'Aluminium' end),
                $3, $2, now() - make_interval(days => (n % 30)::int + 3 - k::int)
           from generate_series(1, $5::int8) n, generate_series(1, 3) k",
        "update branches b set head_id = md5('v' || n || '.3')::uuid
           from generate_series(1, $5::int8) n where b.id = md5('b' || n)::uuid",
        // a branch on every tenth, from v2, one version on it
        "insert into branches (id, item_id, name, from_version, created_by)
         select md5('c' || n)::uuid, md5('i' || n)::uuid, 'second',
                md5('v' || n || '.2')::uuid, $2
           from generate_series(10, $5::int8, 10) n",
        "insert into versions (id, item_id, branch_id, number, parent_id, file_sha256,
                               file_size, title, part_number, properties, manifest,
                               created_by)
         select md5('v' || n || '.4')::uuid, md5('i' || n)::uuid, md5('c' || n)::uuid, 4,
                md5('v' || n || '.2')::uuid, sha256(convert_to('v' || n || '.4', 'UTF8')),
                1000,
                (array['Bracket', 'Housing', 'Shaft', 'Impeller', 'Seal', 'Rotor', 'Bolt',
                       'Plate'])[1 + n % 8] || ' ' || n || ' second',
                'PN-' || n, '{}', $3, $2
           from generate_series(10, $5::int8, 10) n",
        "update branches b set head_id = md5('v' || n || '.4')::uuid
           from generate_series(10, $5::int8, 10) n where b.id = md5('c' || n)::uuid",
        // a lock on every fiftieth
        "insert into locks (branch_id, user_id, device_id)
         select md5('b' || n)::uuid, $2, $4 from generate_series(50, $5::int8, 50) n",
        // a Production release in each project, of every fifth's v2
        "insert into releases (id, project_id, level, state, approvers_needed, submitted_by,
                               decided_at)
         select md5('r' || k)::uuid, ($1::uuid[])[k], 'production', 'released', 0, $2, now()
           from generate_series(1, 4) k",
        "insert into release_lines (release_id, item_id, version_id, revision, stays)
         select md5('r' || (1 + n % 4))::uuid, md5('i' || n)::uuid,
                md5('v' || n || '.2')::uuid, 'A', false
           from generate_series(5, $5::int8, 5) n",
        "insert into revisions (item_id, level, label, version_id, release_id)
         select md5('i' || n)::uuid, 'production', 'A', md5('v' || n || '.2')::uuid,
                md5('r' || (1 + n % 4))::uuid
           from generate_series(5, $5::int8, 5) n",
        // bookmarks, each four on under the one before in its project but
        // every fifth at the top; an item in each, of any project
        "insert into bookmarks (id, project_id, parent_id, name, created_by)
         select md5('k' || n)::uuid, ($1::uuid[])[1 + n % 4],
                case when n % 5 <> 0 and n > 4 then md5('k' || (n - 4))::uuid end,
                'Bookmark ' || n, $2
           from generate_series(1, $6::int8) n",
        "insert into bookmark_items (bookmark_id, item_id, added_by)
         select md5('k' || (1 + n % $6::int8))::uuid, md5('i' || n)::uuid, $2
           from generate_series(1, $5::int8) n",
        // the assembly: its top, 20 sub-assemblies, the 15 they all use,
        // each of 10 of the parts
        "insert into items (id, project_id, kind, created_by)
         select md5('a' || k)::uuid, $1[1], 'assembly', $2 from generate_series(0, 35) k",
        "insert into branches (id, item_id, name, created_by)
         select md5('ab' || k)::uuid, md5('a' || k)::uuid, 'first', $2
           from generate_series(0, 35) k",
        "insert into versions (id, item_id, branch_id, number, file_sha256, file_size, title,
                               manifest, created_by)
         select md5('av' || k)::uuid, md5('a' || k)::uuid, md5('ab' || k)::uuid, 1,
                sha256(convert_to('av' || k, 'UTF8')), 1000,
                case when k = 0 then 'Frame' when k <= 20 then 'Bay ' || k
                     else 'Module ' || k end,
                $3, $2
           from generate_series(0, 35) k",
        "update branches b set head_id = md5('av' || k)::uuid
           from generate_series(0, 35) k where b.id = md5('ab' || k)::uuid",
        "insert into version_refs (version_id, to_item, to_version, kind, count)
         select md5('av0')::uuid, md5('a' || k)::uuid, md5('av' || k)::uuid, 'component', 2
           from generate_series(1, 20) k",
        "insert into version_refs (version_id, to_item, to_version, kind, count)
         select md5('av' || s)::uuid, md5('a' || u)::uuid, md5('av' || u)::uuid, 'component', 3
           from generate_series(1, 20) s, generate_series(21, 35) u",
        // the parts pinned, but those with a main follow it
        "insert into version_refs (version_id, to_item, to_version, follows_main, kind, count)
         select md5('av' || u)::uuid, md5('i' || n)::uuid, md5('v' || n || '.3')::uuid,
                n % 5 = 0, 'component', 4
           from generate_series(21, 35) u,
                generate_series((u - 21) * 10 + 1, (u - 20) * 10) n",
    ];
    let t = Instant::now();
    let mut tx = w.api.pool.begin().await.unwrap();
    for sql in statements {
        sqlx::query(sql)
            .bind(&ids)
            .bind(user)
            .bind(&manifest)
            .bind(device)
            .bind(ITEMS)
            .bind(BOOKMARKS)
            .execute(&mut *tx)
            .await
            .unwrap_or_else(|e| panic!("{e}: {sql}"));
    }
    tx.commit().await.unwrap();
    sqlx::query("analyze").execute(&w.api.pool).await.unwrap();
    println!("generated in {:?}", t.elapsed());
    projects
}

/// How long `f` takes, `runs` times: the slowest and the median.
async fn timed<F, Fut, T>(what: &str, runs: usize, mut f: F) -> (Duration, T)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..runs {
        let t = Instant::now();
        last = Some(f().await);
        times.push(t.elapsed());
    }
    times.sort();
    let (worst, median) = (times[times.len() - 1], times[times.len() / 2]);
    println!("{what}: median {median:?}, slowest {worst:?} of {runs}");
    (worst, last.unwrap())
}

fn under(what: &str, took: Duration, budget: Duration) {
    assert!(
        took <= budget,
        "{what} took {took:?}, over its budget of {budget:?}"
    );
}

#[tokio::test]
async fn an_organisations_size_stays_within_its_budgets() {
    let Some(w) = world().await else { return };
    let projects = generate(&w).await;
    let api = &w.api;
    let s = &w.bea;
    let everything = ITEMS as u32 + 36;

    // the search, a dozen times: past the sixth, on the generic plan
    let (took, found) = timed("search, no words", 12, || {
        api.m::<m::SearchItems>(s, Search::default())
    })
    .await;
    under("a search for everything", took, SEARCH);
    assert_eq!(found.total, everything);
    assert_eq!(found.items.len(), SEARCH_MAX);
    let locked: u32 = found
        .counts
        .locked
        .iter()
        .filter(|c| c.value == LockedBy::Me)
        .map(|c| c.n)
        .sum();
    assert_eq!(locked, (ITEMS / 50) as u32);
    let word = Search {
        q: "Impeller".into(),
        ..Default::default()
    };
    let (took, found) = timed("search, one word", 12, || {
        api.m::<m::SearchItems>(s, word.clone())
    })
    .await;
    under("a search for a word", took, SEARCH);
    assert_eq!(found.total, (ITEMS / 8) as u32);
    let ticked = Search {
        states: vec![ItemState::Production],
        locked: vec![LockedBy::Nobody],
        ..Default::default()
    };
    let (took, _) = timed("search, two filters", 8, || {
        api.m::<m::SearchItems>(s, ticked.clone())
    })
    .await;
    under("a search with filters", took, SEARCH);

    // a project's list, page by page: every item once
    let first = projects[0];
    let t = Instant::now();
    let mut seen: HashSet<ItemId> = HashSet::new();
    let mut slowest = Duration::ZERO;
    let mut offset = 0;
    loop {
        let page = Instant::now();
        let items = api
            .m::<m::ListItems>(
                s,
                ItemQuery {
                    project: first,
                    q: None,
                    kind: None,
                    offset,
                },
            )
            .await;
        slowest = slowest.max(page.elapsed());
        let n = items.len();
        for i in items {
            assert!(seen.insert(i.id), "{} listed twice", i.title);
        }
        if n < LIST_PAGE {
            break;
        }
        offset += n as u32;
    }
    println!(
        "a project's list of {}: {:?} in pages, the slowest {slowest:?}",
        seen.len(),
        t.elapsed()
    );
    under("a page of a list", slowest, PAGE);
    assert_eq!(seen.len() as i64, ITEMS / 4 + 36);

    // items by id, as a bookmark's page asks
    let some: Vec<ItemId> = seen.iter().copied().take(LIST_PAGE).collect();
    let (took, read) = timed("500 items by id", 6, || {
        api.m::<m::ItemSummaries>(
            s,
            ItemIds {
                items: some.clone(),
            },
        )
    })
    .await;
    under("500 items by id", took, SUMMARIES);
    assert_eq!(read.len(), LIST_PAGE);

    // the bill, as it opens and as committed
    let top: (Uuid,) = sqlx::query_as("select md5('av0')::uuid")
        .fetch_one(&api.pool)
        .await
        .unwrap();
    for versions in [BomVersions::Opens, BomVersions::Committed] {
        let (took, bom) = timed(&format!("the bill, {versions:?}"), 4, || {
            api.m::<m::GetBom>(
                s,
                BomQuery {
                    version: VersionId(top.0),
                    versions,
                },
            )
        })
        .await;
        under("the bill", took, BOM);
        assert_eq!(bom.lines.len(), BOM_LINES);
    }

    // every bookmark with its links
    let (took, all) = timed("bookmarks", 4, || {
        api.m::<m::ListBookmarks>(s, m::BookmarkQuery::default())
    })
    .await;
    under("the bookmarks", took, BOOKMARK_LIST);
    assert_eq!(all.len() as i64, BOOKMARKS);
    assert_eq!(
        all.iter().map(|b| b.items.len()).sum::<usize>() as i64,
        ITEMS
    );

    // the same server with every plan generic from the first run
    let options = (*api.pool.connect_options()).clone();
    let generic = PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|c, _| {
            Box::pin(async move {
                c.execute("set plan_cache_mode = force_generic_plan")
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .unwrap();
    let forced = Api::on(generic).await;
    let (took, found) = timed("search, every plan generic", 4, || {
        forced.m::<m::SearchItems>(s, word.clone())
    })
    .await;
    under("a search on generic plans", took, SEARCH);
    assert_eq!(found.total, (ITEMS / 8) as u32);
    let (took, _) = timed("search for everything, every plan generic", 4, || {
        forced.m::<m::SearchItems>(s, Search::default())
    })
    .await;
    under("a search for everything on generic plans", took, SEARCH);
    let (took, _) = timed("500 items by id, every plan generic", 4, || {
        forced.m::<m::ItemSummaries>(
            s,
            ItemIds {
                items: some.clone(),
            },
        )
    })
    .await;
    under("500 items by id on generic plans", took, SUMMARIES);
}
