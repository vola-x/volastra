//! Finding things end to end on a real Postgres: bookmarks in place of
//! folders and the migration that made them, Smart
//! Bookmarks and the search across every project the caller is in, and an assembly's bill of materials.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, OnBranch, OnItem};
use pdm_protocol::*;
use std::collections::BTreeSet;
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(400);

/// A second project, Pumps, with its editor Eli; Bea sees it as a viewer,
/// Cal and Dee not at all.
async fn pumps(w: &World) -> (ProjectId, Session) {
    let p = w
        .api
        .m::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Pumps".into(),
            },
        )
        .await;
    let eli = user(&w.api, &w.admin, "Eli", Some((p.id, Role::Editor))).await;
    w.api
        .m::<m::SetRole>(
            &w.admin,
            SetRole {
                project: p.id,
                user: w.bea.me.user.id,
                role: Role::Viewer,
            },
        )
        .await;
    (p.id, eli)
}

fn new_bookmark(project: ProjectId, parent: Option<BookmarkId>, name: &str) -> NewBookmark {
    NewBookmark {
        project,
        parent,
        name: name.into(),
        search: None,
    }
}

async fn bookmark(
    w: &World,
    s: &Session,
    project: ProjectId,
    parent: Option<BookmarkId>,
    name: &str,
) -> Bookmark {
    w.api
        .m::<m::AddBookmark>(s, new_bookmark(project, parent, name))
        .await
}

async fn marks(w: &World, s: &Session) -> Vec<Bookmark> {
    w.api
        .m::<m::ListBookmarks>(s, m::BookmarkQuery::default())
        .await
}

fn named<'a>(all: &'a [Bookmark], name: &str) -> &'a Bookmark {
    all.iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no bookmark {name}"))
}

fn link(bookmark: &Bookmark, items: &[&Item]) -> Links {
    Links {
        bookmark: bookmark.id,
        items: items.iter().map(|i| i.summary.id).collect(),
    }
}

fn at(item: &Item) -> At {
    At {
        item: item.summary.id,
        version: item.summary.latest,
    }
}

/// Plans a release of `picked` and submits what the plan holds.
async fn release(w: &World, s: &Session, level: Level, picked: &[At]) -> Release {
    let plan = w
        .api
        .m::<m::PlanRelease>(
            s,
            PlanRelease {
                project: w.project,
                level,
                items: picked.to_vec(),
            },
        )
        .await;
    let lines = plan
        .lines
        .iter()
        .map(|l| Line {
            item: l.item,
            version: l.version,
            revision: None,
            raise: None,
            message: None,
        })
        .collect();
    w.api
        .m::<m::SubmitRelease>(
            s,
            SubmitRelease {
                id: ReleaseId::new(),
                project: w.project,
                level,
                lines,
                message: String::new(),
            },
        )
        .await
}

async fn find(w: &World, s: &Session, search: Search) -> Found {
    w.api.m::<m::SearchItems>(s, search).await
}

fn titles(f: &Found) -> Vec<&str> {
    f.items.iter().map(|i| i.title.as_str()).collect()
}

// ------------------------------------------------------------------ bookmarks

#[tokio::test]
async fn bookmarks_nest_and_link_items_of_any_project_each_reader_seeing_their_own() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let (pumps, eli) = pumps(&w).await;
    let bracket = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let impeller = add_item(
        api,
        &eli,
        pumps,
        ItemKind::Part,
        manifest("Impeller"),
        false,
    )
    .await;

    let housing = bookmark(&w, &w.bea, w.project, None, "Housing").await;
    let castings = bookmark(&w, &w.cal, w.project, Some(housing.id), " Castings ").await;
    assert_eq!(castings.name, "Castings", "trimmed");
    assert_eq!(castings.parent, Some(housing.id));
    // Bea sees the Pumps item, so she may link it; each item once
    let linked = api
        .m::<m::LinkItems>(&w.bea, link(&castings, &[&bracket, &impeller, &bracket]))
        .await;
    assert_eq!(
        linked.items,
        [bracket.summary.id, impeller.summary.id],
        "each once, in the order linked"
    );
    api.m::<m::LinkItems>(&w.bea, link(&castings, &[&bracket]))
        .await;
    assert_eq!(named(&marks(&w, &w.bea).await, "Castings").items.len(), 2);
    // Dee sees Brackets' bookmarks, but not the Pumps item linked in one
    assert_eq!(
        named(&marks(&w, &w.dee).await, "Castings").items,
        [bracket.summary.id]
    );
    // Eli is not in Brackets: none of its bookmarks
    assert!(marks(&w, &eli).await.is_empty());

    // a viewer changes nothing; nobody links what they cannot see
    let e = api
        .m_err::<m::AddBookmark>(&w.dee, new_bookmark(w.project, None, "Mine"))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let e = api
        .m_err::<m::LinkItems>(&w.dee, link(&housing, &[&bracket]))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let e = api
        .m_err::<m::LinkItems>(&w.cal, link(&housing, &[&impeller]))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);

    // one name once among its siblings, whatever its case; never blank
    for (parent, name) in [(None, "housing"), (Some(housing.id), "CASTINGS")] {
        let e = api
            .m_err::<m::AddBookmark>(&w.bea, new_bookmark(w.project, parent, name))
            .await;
        assert_eq!(e.code, ErrorCode::Conflict, "{name}");
    }
    let e = api
        .m_err::<m::AddBookmark>(&w.bea, new_bookmark(w.project, None, "  "))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    // only in a bookmark of its own project
    let e = api
        .m_err::<m::AddBookmark>(&eli, new_bookmark(pumps, Some(housing.id), "Rotating"))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);

    // never inside itself
    for parent in [castings.id, housing.id] {
        let e = api
            .m_err::<m::MoveBookmark>(
                &w.bea,
                MoveBookmark {
                    bookmark: housing.id,
                    parent: Some(parent),
                },
            )
            .await;
        assert_eq!(e.code, ErrorCode::Invalid);
    }
    let moved = api
        .m::<m::MoveBookmark>(
            &w.bea,
            MoveBookmark {
                bookmark: castings.id,
                parent: None,
            },
        )
        .await;
    assert_eq!(moved.parent, None);
    let renamed = api
        .m::<m::RenameBookmark>(
            &w.bea,
            RenameBookmark {
                bookmark: castings.id,
                name: "Cast parts".into(),
            },
        )
        .await;
    assert_eq!(renamed.name, "Cast parts");
    assert_eq!(renamed.items.len(), 2);

    // taken out: the item stays as it is
    let out = api
        .m::<m::UnlinkItems>(&w.bea, link(&castings, &[&impeller]))
        .await;
    assert_eq!(out.items, [bracket.summary.id]);

    // deleted with the bookmarks inside it; the items stay
    let ribs = bookmark(&w, &w.bea, w.project, Some(housing.id), "Ribs").await;
    api.m::<m::LinkItems>(&w.bea, link(&ribs, &[&bracket]))
        .await;
    api.m::<m::DeleteBookmark>(
        &w.cal,
        OnBookmark {
            bookmark: housing.id,
        },
    )
    .await;
    let left: Vec<String> = marks(&w, &w.bea)
        .await
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(left, ["Cast parts"]);
    api.m::<m::GetItem>(
        &w.dee,
        OnItem {
            item: bracket.summary.id,
        },
    )
    .await;
    let e = api
        .m_err::<m::RenameBookmark>(
            &w.bea,
            RenameBookmark {
                bookmark: ribs.id,
                name: "Gone".into(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_smart_bookmark_keeps_a_search_and_links_nothing() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let bracket = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let drafts = Search {
        kinds: vec![ItemKind::Part],
        states: vec![ItemState::Draft],
        ..Default::default()
    };
    let smart = api
        .m::<m::AddBookmark>(
            &w.bea,
            NewBookmark {
                search: Some(drafts.clone()),
                ..new_bookmark(w.project, None, "Parts in draft")
            },
        )
        .await;
    assert_eq!(smart.search, Some(drafts));
    let e = api
        .m_err::<m::LinkItems>(&w.bea, link(&smart, &[&bracket]))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let e = api
        .m_err::<m::AddBookmark>(&w.bea, new_bookmark(w.project, Some(smart.id), "Inside"))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let plain = bookmark(&w, &w.bea, w.project, None, "Housing").await;
    let e = api
        .m_err::<m::SetBookmarkSearch>(
            &w.bea,
            SetSearch {
                bookmark: plain.id,
                search: Search::default(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    // "me" in it is whoever opens it
    let mine = Search {
        locked: vec![LockedBy::Me],
        ..Default::default()
    };
    let changed = api
        .m::<m::SetBookmarkSearch>(
            &w.cal,
            SetSearch {
                bookmark: smart.id,
                search: mine.clone(),
            },
        )
        .await;
    assert_eq!(changed.search, Some(mine.clone()));
    assert!(changed.items.is_empty());
    assert_eq!(
        named(&marks(&w, &w.dee).await, "Parts in draft").search,
        Some(mine)
    );
}

#[tokio::test]
async fn a_bookmark_changed_is_heard_in_its_project_and_nowhere_else() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let (_, eli) = pumps(&w).await;
    let addr = api.serve().await;
    let mut dee = Conn::open(&addr, &w.dee, None).await;
    let mut out = Conn::open(&addr, &eli, None).await;
    let b = bookmark(&w, &w.bea, w.project, None, "Housing").await;
    let heard = dee.event().await;
    assert_eq!(heard.project, Some(w.project));
    match heard.event {
        Event::BookmarksChanged { bookmark } => assert_eq!(bookmark, b.id),
        other => panic!("expected the bookmarks changed, heard {other:?}"),
    }
    assert!(out.quiet_for(QUIET).await);
}

/// A database the bookmarks branch migrated before the merge numbered its
/// migrations (bookmarks 8, item_current 9, no output_picture): it gets
/// output_picture, and bookmarks and item_current do not run again (they
/// would fail, their tables there).
#[tokio::test]
async fn a_database_numbered_before_the_merge_gets_what_it_missed_once() {
    let Some(pool) = database().await else {
        eprintln!("skipped: no Postgres for the tests (see tests/common/mod.rs)");
        return;
    };
    sqlx::raw_sql(
        "delete from pdm_migrations where name = 'output_picture';
         update pdm_migrations set version = 8 where name = 'bookmarks';
         update pdm_migrations set version = 9 where name = 'item_current';
         alter table outputs drop constraint outputs_kind_check;
         alter table outputs add constraint outputs_kind_check
             check (kind in ('step', 'pdf', 'thumbnail'));",
    )
    .execute(&pool)
    .await
    .unwrap();
    pdm_server::migrate(&pool).await.unwrap();
    let done: Vec<(i32, String)> = sqlx::query_as(
        "select version, name from pdm_migrations where version between 8 and 10 order by version",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let done: Vec<(i32, &str)> = done.iter().map(|(v, n)| (*v, n.as_str())).collect();
    assert_eq!(
        done,
        [
            (8, "output_picture"),
            (9, "bookmarks"),
            (10, "item_current")
        ]
    );
    let check: String = sqlx::query_scalar(
        "select pg_get_constraintdef(oid) from pg_constraint where conname = 'outputs_kind_check'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(check.contains("picture"), "{check}");
    // and again: nothing to do
    pdm_server::migrate(&pool).await.unwrap();
}

/// A database from before the server's functions and table had their names
/// now gets them, keeps what it recorded, and still refuses a change to what
/// is written once.
#[tokio::test]
async fn a_database_with_the_older_names_gets_the_newer() {
    let Some(pool) = database().await else {
        eprintln!("skipped: no Postgres for the tests (see tests/common/mod.rs)");
        return;
    };
    let old = cad_brand::older::PDM;
    let named = |like: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "select count(*) from pg_proc
                 where pronamespace = current_schema()::regnamespace
                   and (proname like $1 or prosrc like $1)",
            )
            .bind(like)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let functions = named("%pdm\\_%".into()).await;
    assert!(functions > 5, "{functions}");
    // as an older server left it
    sqlx::raw_sql(&format!(
        "alter table pdm_migrations rename to {old}_migrations;
         alter index pdm_migrations_pkey rename to {old}_migrations_pkey;
         do $back$
         declare f record;
         begin
             for f in select oid::regprocedure as called, proname from pg_proc
                 where pronamespace = current_schema()::regnamespace and proname like 'pdm\\_%'
             loop
                 execute format('alter function %s rename to %I',
                     f.called, replace(f.proname, 'pdm', '{old}'));
             end loop;
             for f in select pg_get_functiondef(oid) as def from pg_proc
                 where pronamespace = current_schema()::regnamespace and prosrc like '%pdm%'
             loop
                 execute replace(f.def, 'pdm', '{old}');
             end loop;
         end $back$;"
    ))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(named("%pdm\\_%".into()).await, 0);

    pdm_server::migrate(&pool).await.unwrap();
    assert_eq!(named(format!("%{old}%")).await, 0);
    assert_eq!(named("%pdm\\_%".into()).await, functions);
    let done: i64 = sqlx::query_scalar("select count(*) from pdm_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(done, i64::from(pdm_server::db::SCHEMA));
    let refused = sqlx::raw_sql("truncate versions cascade")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("write-once"), "{refused}");
    // and again: nothing to do
    pdm_server::migrate(&pool).await.unwrap();
}

/// What the folders were (an items column) becomes bookmarks of the same
/// names, nested as the paths were, each item linked into its own.
#[tokio::test]
async fn folders_become_bookmarks_of_their_names_nested_as_their_paths_were() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let (s, p) = (&w.bea, w.project);
    let ribs = add_item(api, s, p, ItemKind::Part, manifest("Ribs"), false).await;
    let cap = add_item(api, s, p, ItemKind::Part, manifest("Cap"), false).await;
    let shaft = add_item(api, s, p, ItemKind::Part, manifest("Shaft"), false).await;
    let loose = add_item(api, s, p, ItemKind::Part, manifest("Loose"), false).await;
    // the database as a server before bookmarks left it
    sqlx::raw_sql(
        "drop table bookmark_items; drop table bookmarks;
         alter table items add column folder text not null default '';
         delete from pdm_migrations where name = 'bookmarks';",
    )
    .execute(&api.pool)
    .await
    .unwrap();
    for (item, folder) in [
        (&ribs, "Housing/Castings"),
        (&cap, "housing"),
        (&shaft, " Rotating /"),
    ] {
        sqlx::query("update items set folder = $2 where id = $1")
            .bind(item.summary.id.0)
            .bind(folder)
            .execute(&api.pool)
            .await
            .unwrap();
    }
    pdm_server::migrate(&api.pool).await.unwrap();

    let all = marks(&w, &w.dee).await;
    // the first of its spellings names it
    let named = |name: &str| {
        all.iter()
            .find(|b| b.name.eq_ignore_ascii_case(name))
            .unwrap_or_else(|| panic!("no bookmark {name}"))
    };
    let (housing, castings, rotating) = (named("Housing"), named("Castings"), named("Rotating"));
    assert_eq!(all.len(), 3, "a folder's name once whatever its case");
    assert_eq!(housing.parent, None);
    assert_eq!(castings.parent, Some(housing.id));
    assert_eq!(rotating.parent, None);
    assert_eq!(castings.items, [ribs.summary.id]);
    assert_eq!(housing.items, [cap.summary.id]);
    assert_eq!(rotating.items, [shaft.summary.id]);
    assert!(all.iter().all(|b| !b.items.contains(&loose.summary.id)));
    let column: Option<String> = sqlx::query_scalar(
        "select column_name::text from information_schema.columns
          where table_name = 'items' and column_name = 'folder'",
    )
    .fetch_optional(&api.pool)
    .await
    .unwrap();
    assert_eq!(column, None);
}

// ------------------------------------------------------------------ search

#[tokio::test]
async fn search_finds_across_the_callers_projects_and_counts_each_filter() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    let (pumps, eli) = pumps(&w).await;
    let (bea, cal, p) = (&w.bea, &w.cal, w.project);
    // Bea and Cal each hold their own; the pin is released at Production,
    // the drawing waits for review
    add_item(api, bea, p, ItemKind::Part, manifest("Bracket"), true).await;
    add_item(api, cal, p, ItemKind::Assembly, manifest("Hinge"), true).await;
    let pin = add_item(api, bea, p, ItemKind::Part, manifest("Pin"), false).await;
    let sheet = add_item(
        api,
        bea,
        p,
        ItemKind::Drawing,
        manifest("Hinge drawing"),
        false,
    )
    .await;
    let pump = add_item(
        api,
        &eli,
        pumps,
        ItemKind::Part,
        manifest("Pump bracket"),
        false,
    )
    .await;
    release(&w, bea, Level::Production, &[at(&pin)]).await;
    let mut l = Lifecycle::default();
    l.approval.prototype = Approval {
        needed: true,
        approvers: 1,
        by: Role::Approver,
    };
    api.m::<m::SetOrgSettings>(&w.admin, l).await;
    let r = release(&w, bea, Level::Prototype, &[at(&sheet)]).await;
    assert_eq!(r.state, ReleaseState::InReview);

    let all = find(&w, bea, Search::default()).await;
    assert_eq!(
        titles(&all),
        ["Bracket", "Hinge", "Hinge drawing", "Pin", "Pump bracket"]
    );
    assert_eq!(all.total, 5);
    // Dee is not in Pumps
    let dees = find(&w, &w.dee, Search::default()).await;
    assert!(!titles(&dees).contains(&"Pump bracket"));
    assert_eq!(dees.total, 4);

    let words = |q: &str| Search {
        q: q.into(),
        ..Default::default()
    };
    let brackets = find(&w, bea, words("BRACKET")).await;
    let brackets: BTreeSet<&str> = titles(&brackets).into_iter().collect();
    assert_eq!(brackets, BTreeSet::from(["Bracket", "Pump bracket"]));
    let two = find(&w, bea, words("hinge drawing")).await;
    assert_eq!(
        titles(&two)[0],
        "Hinge drawing",
        "every word, closest first"
    );
    assert!(!titles(&two).contains(&"Pin"));

    // kinds counted with no other filter; the kind filter narrows
    let parts = find(
        &w,
        bea,
        Search {
            kinds: vec![ItemKind::Part],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(titles(&parts), ["Bracket", "Pin", "Pump bracket"]);
    let n = |k: &[Count<ItemKind>]| k.iter().map(|c| (c.value, c.n)).collect::<Vec<_>>();
    assert_eq!(
        n(&parts.counts.kinds),
        [
            (ItemKind::Part, 3),
            (ItemKind::Assembly, 1),
            (ItemKind::Drawing, 1)
        ]
    );
    // the states, counted against the kind filter (parts only)
    assert_eq!(
        parts
            .counts
            .states
            .iter()
            .map(|c| (c.value, c.n))
            .collect::<Vec<_>>(),
        [(ItemState::Draft, 2), (ItemState::Production, 1)]
    );
    let state = |s: ItemState| Search {
        states: vec![s],
        ..Default::default()
    };
    assert_eq!(
        titles(&find(&w, bea, state(ItemState::Production)).await),
        ["Pin"]
    );
    assert_eq!(
        titles(&find(&w, bea, state(ItemState::InReview)).await),
        ["Hinge drawing"]
    );

    // locked by: me is whoever searches
    let locked = |by: LockedBy| Search {
        locked: vec![by],
        ..Default::default()
    };
    assert_eq!(
        titles(&find(&w, bea, locked(LockedBy::Me)).await),
        ["Bracket"]
    );
    assert_eq!(
        titles(&find(&w, cal, locked(LockedBy::Me)).await),
        ["Hinge"]
    );
    assert_eq!(
        titles(&find(&w, bea, locked(LockedBy::Others)).await),
        ["Hinge"]
    );
    assert_eq!(
        titles(&find(&w, bea, locked(LockedBy::Nobody)).await),
        ["Hinge drawing", "Pin", "Pump bracket"]
    );

    // a project; its counts the most found first
    let in_pumps = find(
        &w,
        bea,
        Search {
            projects: vec![pumps],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(titles(&in_pumps), ["Pump bracket"]);
    assert_eq!(
        in_pumps
            .counts
            .projects
            .iter()
            .map(|c| (c.value, c.n))
            .collect::<Vec<_>>(),
        [(p, 4), (pumps, 1)]
    );

    // a bookmark: what it links that each may see
    let b = bookmark(&w, bea, p, None, "Review").await;
    api.m::<m::LinkItems>(bea, link(&b, &[&pin, &pump])).await;
    let in_b = Search {
        bookmarks: vec![b.id],
        ..Default::default()
    };
    assert_eq!(
        titles(&find(&w, bea, in_b.clone()).await),
        ["Pin", "Pump bracket"]
    );
    assert_eq!(titles(&find(&w, &w.dee, in_b).await), ["Pin"]);

    // who made it, by name
    let by_cal = find(
        &w,
        bea,
        Search {
            created_by: vec![cal.me.user.id],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(titles(&by_cal), ["Hinge"]);
    assert_eq!(
        by_cal
            .counts
            .created_by
            .iter()
            .map(|c| (c.value.name.as_str(), c.n))
            .collect::<Vec<_>>(),
        [("Bea", 3), ("Cal", 1), ("Eli", 1)]
    );

    // all of it was changed just now: Earlier finds nothing, but stays
    let earlier = find(
        &w,
        bea,
        Search {
            changed: vec![Changed::Earlier],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(earlier.total, 0);
    assert_eq!(
        earlier
            .counts
            .changed
            .iter()
            .map(|c| (c.value, c.n))
            .collect::<Vec<_>>(),
        [(Changed::Day, 5), (Changed::Earlier, 0)]
    );
}

// ------------------------------------------------------------------ bill of materials

async fn bom(w: &World, s: &Session, version: VersionId, versions: BomVersions) -> Bom {
    w.api
        .m::<m::GetBom>(s, BomQuery { version, versions })
        .await
}

/// Each line's depth, title, quantity and version number.
fn shape(b: &Bom) -> Vec<(u32, &str, u32, u32)> {
    b.lines
        .iter()
        .map(|l| (l.depth, l.title.as_str(), l.qty, l.number))
        .collect()
}

#[tokio::test]
async fn a_bill_of_materials_follows_what_each_line_follows_or_was_committed_with() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let (s, p) = (&w.bea, w.project);
    let (_, eli) = pumps(&w).await;
    let bolt = add_item(api, s, p, ItemKind::Part, manifest("Bolt"), false).await;
    let shaft = add_item(api, s, p, ItemKind::Part, manifest("Shaft"), true).await;
    let housing = add_item(api, s, p, ItemKind::Part, manifest("Housing"), false).await;
    release(&w, s, Level::Production, &[at(&housing)]).await;
    let uses = |item: &Item, follows: Option<Follow>, count: u32| Reference {
        sets: vec![],
        item: item.summary.id,
        version: item.summary.latest,
        follows,
        kind: RefKind::Component,
        count,
        in_default: None,
        configurations: vec![],
    };
    // the rotor follows the shaft's branch and pins its bolts; the pump
    // follows the rotor's, pins its bolts, and follows the housing's main
    let mut rm = manifest("Rotor");
    rm.references.push(uses(
        &shaft,
        Some(Follow::Branch(first_branch(&shaft).id)),
        1,
    ));
    rm.references.push(uses(&bolt, None, 4));
    let rotor = add_item(api, s, p, ItemKind::Assembly, rm, false).await;
    let mut pm = manifest("Pump");
    pm.references.push(uses(
        &rotor,
        Some(Follow::Branch(first_branch(&rotor).id)),
        2,
    ));
    pm.references.push(uses(&bolt, None, 12));
    pm.references.push(uses(&housing, Some(Follow::Main), 1));
    let pump = add_item(api, s, p, ItemKind::Assembly, pm, false).await;
    let mut dm = manifest("Pump drawing");
    dm.references.push(Reference {
        kind: RefKind::Model,
        ..uses(&pump, None, 1)
    });
    let drawing = add_item(api, s, p, ItemKind::Drawing, dm, false).await;

    // since: the shaft's branch moved on, the housing was released again
    let mut sm = manifest("Shaft");
    sm.properties.insert("material".into(), "Steel".into());
    sm.mass_kg = Some(0.5);
    api.m::<m::CommitVersion>(
        s,
        next(first_branch(&shaft).id, shaft.summary.latest, sm, 2, false),
    )
    .await;
    let housing_branch = first_branch(&housing).id;
    api.m::<m::TakeLock>(
        s,
        OnBranch {
            branch: housing_branch,
        },
    )
    .await;
    let housing2 = api
        .m::<m::CommitVersion>(
            s,
            next(
                housing_branch,
                housing.summary.latest,
                manifest("Housing"),
                2,
                false,
            ),
        )
        .await;
    release(
        &w,
        s,
        Level::Production,
        &[At {
            item: housing.summary.id,
            version: housing2.id,
        }],
    )
    .await;

    // as it opens now: the housing's main is B, the shaft's head v2
    let opens = bom(&w, &w.dee, pump.summary.latest, BomVersions::Opens).await;
    assert_eq!(
        shape(&opens),
        [
            (0, "Bolt", 12, 1),
            (0, "Housing", 1, 2),
            (0, "Rotor", 2, 1),
            (1, "Bolt", 4, 1),
            (1, "Shaft", 1, 2),
        ]
    );
    let line = |b: &Bom, depth: u32, title: &str| {
        b.lines
            .iter()
            .find(|l| l.depth == depth && l.title == title)
            .cloned()
            .unwrap()
    };
    let h = line(&opens, 0, "Housing");
    assert_eq!(h.revision.map(|r| r.label), Some("B".into()));
    assert_eq!(h.newer, None);
    let sh = line(&opens, 1, "Shaft");
    assert_eq!(sh.mass_kg, Some(0.5));
    assert_eq!(
        sh.properties.get("material").map(String::as_str),
        Some("Steel")
    );
    // flat: parts once, the quantities multiplied down
    assert_eq!(
        opens
            .flat()
            .iter()
            .map(|f| (f.line.title.as_str(), f.qty))
            .collect::<Vec<_>>(),
        [("Bolt", 20), ("Housing", 1), ("Shaft", 2)]
    );

    // as committed: what the pump and the rotor were committed with
    let committed = bom(&w, s, pump.summary.latest, BomVersions::Committed).await;
    assert_eq!(
        shape(&committed),
        [
            (0, "Bolt", 12, 1),
            (0, "Housing", 1, 1),
            (0, "Rotor", 2, 1),
            (1, "Bolt", 4, 1),
            (1, "Shaft", 1, 1),
        ]
    );
    let h = line(&committed, 0, "Housing");
    assert_eq!(h.revision.map(|r| r.label), Some("A".into()));
    assert_eq!(h.newer.map(|r| r.label), Some("B".into()), "a newer main");

    // what pins the pump has it as it was committed, as the app opens it: nothing in it follows
    let mut sm = manifest("Skid");
    sm.references.push(uses(&pump, None, 1));
    let skid = add_item(api, s, p, ItemKind::Assembly, sm, false).await;
    assert_eq!(
        shape(&bom(&w, s, skid.summary.latest, BomVersions::Opens).await),
        [
            (0, "Pump", 1, 1),
            (1, "Bolt", 12, 1),
            (1, "Housing", 1, 1),
            (1, "Rotor", 2, 1),
            (2, "Bolt", 4, 1),
            (2, "Shaft", 1, 1),
        ]
    );

    // a drawing's models are not lines
    assert!(
        bom(&w, s, drawing.summary.latest, BomVersions::Opens)
            .await
            .lines
            .is_empty()
    );
    // someone not in the project reads none of it
    let e = api
        .m_err::<m::GetBom>(
            &eli,
            BomQuery {
                version: pump.summary.latest,
                versions: BomVersions::Opens,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);

    // as released: never, until it is; then what the release froze
    let e = api
        .m_err::<m::GetBom>(
            s,
            BomQuery {
                version: pump.summary.latest,
                versions: BomVersions::Released,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    assert!(e.message.contains("never released"), "{}", e.message);
    let r = release(&w, s, Level::Prototype, &[at(&pump)]).await;
    let released = bom(&w, s, pump.summary.latest, BomVersions::Released).await;
    let frozen = |of: ItemId| -> BTreeSet<(ItemId, VersionId, u32)> {
        r.uses
            .iter()
            .filter(|u| u.item == of && u.kind == RefKind::Component)
            .map(|u| (u.uses, u.version, u.count))
            .collect()
    };
    let at_depth = |d: u32| -> BTreeSet<(ItemId, VersionId, u32)> {
        released
            .lines
            .iter()
            .filter(|l| l.depth == d)
            .map(|l| (l.item, l.version, l.qty))
            .collect()
    };
    assert_eq!(at_depth(0), frozen(pump.summary.id));
    assert_eq!(at_depth(1), frozen(rotor.summary.id));
}

// ------------------------------------------------------- what pages read

/// A bookmark read alone, as a client reads the one an event names: none
/// once it is gone, none to someone outside its project.
#[tokio::test]
async fn one_bookmark_is_read_alone_and_a_gone_one_reads_as_none() {
    let Some(w) = world().await else { return };
    let (pumps, eli) = pumps(&w).await;
    let b = bookmark(&w, &eli, pumps, None, "Impellers").await;
    bookmark(&w, &eli, pumps, None, "Seals").await;
    let only = |id: BookmarkId| m::BookmarkQuery { only: Some(id) };
    let read = w.api.m::<m::ListBookmarks>(&eli, only(b.id)).await;
    assert_eq!(read.as_slice(), std::slice::from_ref(&b));
    assert!(
        w.api
            .m::<m::ListBookmarks>(&w.cal, only(b.id))
            .await
            .is_empty(),
        "Cal is not in Pumps"
    );
    w.api
        .m::<m::DeleteBookmark>(&eli, OnBookmark { bookmark: b.id })
        .await;
    assert!(
        w.api
            .m::<m::ListBookmarks>(&eli, only(b.id))
            .await
            .is_empty()
    );
    assert_eq!(marks(&w, &eli).await.len(), 1);
}

/// Items read by id (a bookmark's, a bill's), each as its reader may see
/// it; a list a page at a time.
#[tokio::test]
async fn items_are_read_by_id_as_their_reader_may_see_them_and_lists_by_page() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let (pumps, eli) = pumps(&w).await;
    let bracket = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let impeller = add_item(
        api,
        &eli,
        pumps,
        ItemKind::Part,
        manifest("Impeller"),
        false,
    )
    .await;
    let ids = |items: &[ItemId]| m::ItemIds {
        items: items.to_vec(),
    };
    let asked = [bracket.summary.id, impeller.summary.id, ItemId::new()];
    let titles =
        |found: Vec<ItemSummary>| -> Vec<String> { found.into_iter().map(|s| s.title).collect() };
    // Cal is not in Pumps; Bea sees it as a viewer; the admin sees all
    let cal = api.m::<m::ItemSummaries>(&w.cal, ids(&asked)).await;
    assert_eq!(titles(cal), ["Bracket"]);
    let bea = api.m::<m::ItemSummaries>(&w.bea, ids(&asked)).await;
    assert_eq!(bea[0], bracket.summary);
    assert_eq!(titles(bea), ["Bracket", "Impeller"]);
    assert_eq!(
        titles(api.m::<m::ItemSummaries>(&w.admin, ids(&asked)).await),
        ["Bracket", "Impeller"]
    );
    let too_many: Vec<ItemId> = (0..=m::LIST_PAGE).map(|_| ItemId::new()).collect();
    assert_eq!(
        api.m_err::<m::ItemSummaries>(&w.bea, ids(&too_many))
            .await
            .code,
        ErrorCode::Invalid
    );

    // a page from an offset, in the same order every time
    for t in ["Clip", "Arm"] {
        add_item(api, &w.bea, w.project, ItemKind::Part, manifest(t), false).await;
    }
    let page = |offset: u32| m::ItemQuery {
        project: w.project,
        q: None,
        kind: None,
        offset,
    };
    let all = api.m::<m::ListItems>(&w.dee, page(0)).await;
    assert_eq!(titles(all), ["Arm", "Bracket", "Clip"]);
    assert_eq!(
        titles(api.m::<m::ListItems>(&w.dee, page(2)).await),
        ["Clip"]
    );
    assert!(api.m::<m::ListItems>(&w.dee, page(3)).await.is_empty());
}

// ------------------------------------------------------------------ properties

/// An item is found by any of its model's properties' values, the item's own and what one of its configurations'
/// come to, whatever their case; an item committed before keeps its part
/// number and description.
#[tokio::test]
async fn an_item_is_found_by_a_custom_propertys_value() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let mut m = manifest("Hex Standoff");
    m.part_number = Some("SO-4".into());
    m.properties.insert("supplier".into(), "Brassworks".into());
    m.properties
        .insert("description".into(), "Standoff M4".into());
    m.configurations = vec![
        ItemConfiguration {
            id: 1,
            name: "Short".into(),
            default: true,
            ..Default::default()
        },
        ItemConfiguration {
            id: 2,
            name: "Long".into(),
            part_number: Some("SO-4-L".into()),
            properties: [("finish".to_owned(), "Anodised".to_owned())].into(),
            ..Default::default()
        },
    ];
    add_item(api, &w.bea, w.project, ItemKind::Part, m, false).await;
    add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Rail Cover"),
        false,
    )
    .await;
    for q in ["brassworks", "Anodised", "standoff m4"] {
        let found = find(
            &w,
            &w.bea,
            Search {
                q: q.into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(titles(&found), ["Hex Standoff"], "{q}");
    }
    // a manifest from before properties: its part number and description
    let old: Manifest = serde_json::from_str(
        r#"{"title": "Bracket", "part_number": "BR-7", "properties": {"description": "A bracket"}}"#,
    )
    .unwrap();
    assert_eq!(old.part_number.as_deref(), Some("BR-7"));
    assert_eq!(
        old.properties.get("description").map(String::as_str),
        Some("A bracket")
    );
}

// ------------------------------------------------------------------ configurations

/// An item is found by one of its configurations' part numbers or names, its summary lists them, and where-used says which of
/// them each user uses.
#[tokio::test]
async fn a_configuration_is_found_by_its_part_number_and_where_used_names_it() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let mut bm = manifest("Angle Bracket");
    bm.part_number = Some("AB".into());
    bm.configurations = [("40 mm", "AB-1040"), ("80 mm", "AB-1080")]
        .iter()
        .enumerate()
        .map(|(i, (name, number))| ItemConfiguration {
            id: i as u64 + 1,
            name: (*name).to_owned(),
            default: i == 0,
            part_number: Some((*number).to_owned()),
            description: None,
            properties: Default::default(),
            display_only: false,
        })
        .collect();
    let bracket = add_item(api, &w.bea, w.project, ItemKind::Part, bm, false).await;
    add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Rail Cover"),
        false,
    )
    .await;

    // by a configuration's part number, and by its name
    for q in ["AB-1080", "ab-1080", "80 mm"] {
        let found = find(
            &w,
            &w.bea,
            Search {
                q: q.into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(titles(&found), ["Angle Bracket"], "{q}");
        let s = &found.items[0];
        assert_eq!(s.configurations.len(), 2);
        assert_eq!(
            s.configuration_found(&q.to_lowercase())
                .map(|c| c.name.as_str()),
            Some("80 mm"),
            "{q}"
        );
    }
    // found by its own title: no configuration is singled out
    let found = find(
        &w,
        &w.bea,
        Search {
            q: "bracket".into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(found.items[0].configuration_found("bracket"), None);

    // an assembly using the 80 mm twice and the 40 mm once says so
    let mut mount = manifest("Mount Assembly");
    mount.references.push(Reference {
        sets: vec![],
        item: bracket.summary.id,
        version: bracket.summary.latest,
        follows: None,
        kind: RefKind::Component,
        count: 3,
        in_default: None,
        configurations: vec![
            UsedConfiguration {
                id: 2,
                count: 2,
                in_default: None,
            },
            UsedConfiguration {
                id: 1,
                count: 1,
                in_default: None,
            },
        ],
    });
    add_item(api, &w.bea, w.project, ItemKind::Assembly, mount, false).await;
    let used = api
        .m::<m::WhereUsed>(
            &w.bea,
            m::OnItem {
                item: bracket.summary.id,
            },
        )
        .await;
    assert_eq!(used.len(), 1);
    assert_eq!(used[0].title, "Mount Assembly");
    assert_eq!(
        used[0].reference.configurations,
        vec![
            UsedConfiguration {
                id: 2,
                count: 2,
                in_default: None
            },
            UsedConfiguration {
                id: 1,
                count: 1,
                in_default: None
            },
        ]
    );
}
