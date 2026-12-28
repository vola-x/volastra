//! The PDM's methods end to end on a real Postgres (tests/common/mod.rs),
//! over HTTP: setting up, signing in, who may do what, items, versions,
//! branches, locks never broken, where-used, search, and history that cannot be
//! changed.

mod common;

use axum::http::Method as Verb;
use common::*;
use pdm_protocol::methods::{self as m, NoParams, OnBranch, OnDevice, OnItem, OnVersion};
use pdm_protocol::*;
use serde_json::{Value, json};

const NONE: Value = Value::Null;

/// A change made to a request to make it wrong.
type Change<'a, T> = dyn Fn(&mut T) + 'a;

#[tokio::test]
async fn setup_happens_once_and_each_computer_signs_in_with_its_own_token() {
    let Some(api) = api!() else { return };
    let hello: Hello = api.ok(Verb::GET, "/v1/hello", None, NONE).await;
    assert!(!hello.set_up);
    assert_eq!(hello.protocol, PROTOCOL);
    let e = api
        .err(
            Verb::POST,
            "/v1/sessions",
            None,
            json!({"email": "ada@example.com", "password": PASSWORD, "device_name": "x"}),
        )
        .await;
    assert_eq!(e.code, ErrorCode::NotSetUp);

    let ada = setup(&api).await;
    assert!(ada.token.starts_with("pnt_"));
    assert!(ada.me.user.admin);
    assert_eq!(ada.me.org.name, "Workshop");
    let hello: Hello = api.ok(Verb::GET, "/v1/hello", None, NONE).await;
    assert!(hello.set_up);
    let again = api
        .err(
            Verb::POST,
            "/v1/setup",
            None,
            json!({"org_name": "Other", "email": "eve@example.com", "name": "Eve",
                   "password": PASSWORD, "device_name": "x"}),
        )
        .await;
    assert_eq!(again.code, ErrorCode::AlreadySetUp);

    for (email, password) in [
        ("ada@example.com", "wrong password"),
        ("eve@example.com", PASSWORD),
    ] {
        let e = api
            .err(
                Verb::POST,
                "/v1/sessions",
                None,
                json!({"email": email, "password": password, "device_name": "x"}),
            )
            .await;
        assert_eq!(e.code, ErrorCode::Unauthorised);
    }

    // a second computer: its own token, both listed
    let desk = sign_in(&api, "ADA@example.com", "Ada's desktop").await;
    assert_ne!(desk.token, ada.token);
    assert_ne!(desk.me.device.id, ada.me.device.id);
    let devices = api.m::<m::ListDevices>(&desk, NoParams {}).await;
    assert_eq!(devices.len(), 2);

    for token in [None, Some("pnt_nonsense")] {
        let e = api.err(Verb::POST, "/v1/call/me.get", token, NONE).await;
        assert_eq!(e.code, ErrorCode::Unauthorised);
    }

    // the laptop signed out from the desktop: only the laptop stops working
    api.m::<m::RevokeDevice>(
        &desk,
        OnDevice {
            device: ada.me.device.id,
        },
    )
    .await;
    let e = api.m_err::<m::GetMe>(&ada, NoParams {}).await;
    assert_eq!(e.code, ErrorCode::Unauthorised);
    let me = api.m::<m::GetMe>(&desk, NoParams {}).await;
    assert_eq!(me.device.name, "Ada's desktop");

    // signing out
    api.m::<m::SignOut>(&desk, NoParams {}).await;
    let e = api.m_err::<m::GetMe>(&desk, NoParams {}).await;
    assert_eq!(e.code, ErrorCode::Unauthorised);
}

#[tokio::test]
async fn hello_names_the_org_and_where_its_store_is() {
    let Some(api) = api!() else { return };
    let hello: Hello = api.ok(Verb::GET, "/v1/hello", None, NONE).await;
    assert_eq!(hello.org, None, "nobody's yet");

    let ada: Session = api
        .ok(
            Verb::POST,
            "/v1/setup",
            None,
            Setup {
                org_name: "Workshop".into(),
                email: "ada@example.com".into(),
                name: "Ada".into(),
                password: PASSWORD.into(),
                device_name: "Ada's laptop".into(),
                store_location: " /Users/ada/Pdm/store ".into(),
                secret: None,
            },
        )
        .await;
    assert_eq!(ada.me.org.store_location, "/Users/ada/Pdm/store");
    let hello: Hello = api.ok(Verb::GET, "/v1/hello", None, NONE).await;
    assert_eq!(
        hello.org,
        Some(HelloOrg {
            name: "Workshop".into(),
            store_location: "/Users/ada/Pdm/store".into(),
            id: Some(ada.me.org.id),
        })
    );

    // an admin moves it; nobody else may
    let bob = user(&api, &ada, "Bob", None).await;
    let e = api
        .m_err::<m::SetStoreLocation>(
            &bob,
            StoreLocation {
                location: "/tmp/elsewhere".into(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let org = api
        .m::<m::SetStoreLocation>(
            &ada,
            StoreLocation {
                location: "/Volumes/engineering/pdm".into(),
            },
        )
        .await;
    assert_eq!(org.store_location, "/Volumes/engineering/pdm");
    assert_eq!(org.id, ada.me.org.id);
    let me = api.m::<m::GetMe>(&bob, NoParams {}).await;
    assert_eq!(me.org.store_location, "/Volumes/engineering/pdm");
    let hello: Hello = api.ok(Verb::GET, "/v1/hello", None, NONE).await;
    assert_eq!(
        hello.org.map(|o| o.store_location),
        Some("/Volumes/engineering/pdm".into())
    );
}

#[tokio::test]
async fn admins_say_who_may_do_what() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let e = api
        .m_err::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Brackets".into(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    let e = api
        .m_err::<m::AddProject>(
            &w.bea,
            NewProject {
                name: "Mine".into(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let new_user = |email: &str| NewUser {
        email: email.into(),
        name: "X".into(),
        password: PASSWORD.into(),
        admin: false,
    };
    let e = api
        .m_err::<m::AddUser>(&w.bea, new_user("x@example.com"))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let e = api
        .m_err::<m::AddUser>(&w.admin, new_user("BEA@example.com"))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);

    let mine = api.m::<m::ListProjects>(&w.bea, NoParams {}).await;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].role, Role::Editor);
    let members = api
        .m::<m::ListMembers>(&w.dee, m::OnProject { project: w.project })
        .await;
    let names: Vec<_> = members.iter().map(|m| m.user.name.as_str()).collect();
    assert_eq!(names, ["Bea", "Cal", "Dee"]);

    // someone in no project sees none of it
    let eli = user(api, &w.admin, "Eli", None).await;
    assert!(api.m::<m::ListProjects>(&eli, NoParams {}).await.is_empty());
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let e = api
        .m_err::<m::GetItem>(
            &eli,
            OnItem {
                item: item.summary.id,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    // an editor does not set roles
    let e = api
        .m_err::<m::SetRole>(
            &w.bea,
            SetRole {
                project: w.project,
                user: eli.me.user.id,
                role: Role::Admin,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn a_new_item_is_its_first_version_on_its_first_branch() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let mut man = manifest("  Bracket ");
    man.part_number = Some(" BRK-100 ".into());
    let item = add_item(api, &w.bea, w.project, ItemKind::Part, man, true).await;
    assert_eq!(item.summary.title, "Bracket");
    assert_eq!(item.summary.part_number.as_deref(), Some("BRK-100"));
    assert_eq!(item.branches.len(), 1);
    let first = first_branch(&item);
    assert_eq!(first.name, "first");
    assert_eq!(first.head, item.summary.latest);
    assert_eq!(first.from, None);
    assert_eq!(item.summary.main, None);
    let lock = first.lock.as_ref().unwrap();
    assert_eq!(item.summary.locks, vec![lock.clone()]);
    assert_eq!(lock.user.name, "Bea");
    assert_eq!(lock.device.name, "Bea's computer");
    assert_eq!(item.created_by.name, "Bea");

    let versions = api
        .m::<m::ListVersions>(
            &w.dee,
            OnItem {
                item: item.summary.id,
            },
        )
        .await;
    assert_eq!(versions.len(), 1);
    let v = &versions[0];
    assert_eq!((v.number, v.parent, v.branch), (1, None, first.id));
    assert_eq!(v.file, file(1));
    assert_eq!(v.manifest.title, "Bracket");
    let same = api
        .m::<m::GetVersion>(&w.dee, OnVersion { version: v.id })
        .await;
    assert_eq!(&same, v);

    let bad = |f: &Change<'_, NewItem>| {
        let mut n = new_item(w.project, ItemKind::Part, manifest("Plate"), false);
        f(&mut n);
        n
    };
    let cases: [(&Change<'_, NewItem>, ErrorCode); 6] = [
        (&|n| n.branch_name = "main".into(), ErrorCode::Invalid),
        (
            &|n| n.first.parent = Some(VersionId::new()),
            ErrorCode::Invalid,
        ),
        (&|n| n.first.manifest.title = " ".into(), ErrorCode::Invalid),
        (&|n| n.first.file.sha256 = "abc".into(), ErrorCode::Invalid),
        (&|n| n.id = item.summary.id, ErrorCode::Conflict),
        (
            &|n| n.copied_from = Some(VersionId::new()),
            ErrorCode::Invalid,
        ),
    ];
    for (f, code) in cases {
        let e = api.m_err::<m::AddItem>(&w.bea, bad(f)).await;
        assert_eq!(e.code, code, "{}", e.message);
    }
    let e = api.m_err::<m::AddItem>(&w.dee, bad(&|_| {})).await;
    assert_eq!(e.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn only_the_lock_holder_commits_and_only_from_the_head() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        true,
    )
    .await;
    let first = first_branch(&item).id;
    let v1 = item.summary.latest;
    let on = OnBranch { branch: first };

    let e = api.m_err::<m::TakeLock>(&w.cal, on).await;
    assert_eq!(e.code, ErrorCode::Locked);
    assert_eq!(e.lock.unwrap().user.name, "Bea");
    let e = api
        .m_err::<m::CommitVersion>(&w.cal, next(first, v1, manifest("Bracket"), 2, false))
        .await;
    assert_eq!(e.code, ErrorCode::Locked);

    let v2 = api
        .m::<m::CommitVersion>(&w.bea, next(first, v1, manifest("Bracket"), 2, true))
        .await;
    assert_eq!((v2.number, v2.parent), (2, Some(v1)));
    // from a head that moved on
    let e = api
        .m_err::<m::CommitVersion>(&w.bea, next(first, v1, manifest("Bracket"), 3, true))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(e.message.contains("newer version, v2"), "{}", e.message);

    // Bea on another computer: the lock is hers, not a computer's, so she commits from there too, and a lock kept
    // moves to where it was committed from
    let bea2 = sign_in(api, "bea@example.com", "Bea's desktop").await;
    let v3 = api
        .m::<m::CommitVersion>(&bea2, next(first, v2.id, manifest("Bracket"), 3, true))
        .await;
    assert_eq!((v3.number, v3.parent), (3, Some(v2.id)));
    let held = api.m::<m::TakeLock>(&bea2, on).await;
    assert_eq!(held.device.id, bea2.me.device.id);
    // her first computer's work stood on v2: refused, neither lost
    let e = api
        .m_err::<m::CommitVersion>(&w.bea, next(first, v2.id, manifest("Bracket"), 4, true))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    // taking it again on the first moves it back there
    let held = api.m::<m::TakeLock>(&w.bea, on).await;
    assert_eq!(held.device.id, w.bea.me.device.id);

    // committed without keeping it: Cal may take it, and Bea may not commit
    let v4 = api
        .m::<m::CommitVersion>(&w.bea, next(first, v3.id, manifest("Bracket"), 4, false))
        .await;
    let lock = api.m::<m::TakeLock>(&w.cal, on).await;
    assert_eq!(lock.user.name, "Cal");
    let e = api
        .m_err::<m::CommitVersion>(&w.bea, next(first, v4.id, manifest("Bracket"), 5, false))
        .await;
    assert_eq!(e.code, ErrorCode::Locked);
    // Bea cannot let go of Cal's lock; Cal can, twice
    let e = api.m_err::<m::ReleaseLock>(&w.bea, on).await;
    assert_eq!(e.code, ErrorCode::Locked);
    for _ in 0..2 {
        api.m::<m::ReleaseLock>(&w.cal, on).await;
    }
    let item = api
        .m::<m::GetItem>(
            &w.dee,
            OnItem {
                item: item.summary.id,
            },
        )
        .await;
    assert_eq!(item.summary.latest, v4.id);
    assert!(item.summary.locks.is_empty());
}

#[tokio::test]
async fn of_two_taking_a_lock_at_once_exactly_one_gets_it() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    for round in 0..5 {
        let item = add_item(
            api,
            &w.admin,
            w.project,
            ItemKind::Part,
            manifest(&format!("Part {round}")),
            false,
        )
        .await;
        let path = format!("/v1/call/{}", <m::TakeLock as Method>::NAME);
        let body = json!({"branch": first_branch(&item).id});
        let (a, b) = tokio::join!(
            api.request(Verb::POST, &path, Some(&w.bea.token), Some(body.clone())),
            api.request(Verb::POST, &path, Some(&w.cal.token), Some(body)),
        );
        let won = [a.0.is_success(), b.0.is_success()];
        assert_eq!(won.iter().filter(|w| **w).count(), 1, "{a:?} {b:?}");
        let loser = if won[0] { &b.1 } else { &a.1 };
        assert_eq!(loser["code"], "locked");
    }
}

#[tokio::test]
async fn checked_in_history_cannot_be_changed_even_from_sql() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let part = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Pin"),
        false,
    )
    .await;
    let mut man = manifest("Hinge");
    man.references.push(Reference {
        sets: vec![],
        item: part.summary.id,
        version: part.summary.latest,
        follows: None,
        kind: RefKind::Component,
        count: 2,
        in_default: None,
        configurations: vec![],
    });
    add_item(api, &w.bea, w.project, ItemKind::Assembly, man, false).await;
    for sql in [
        "update versions set message = 'rewritten'",
        "delete from versions",
        "truncate versions cascade",
        "update version_refs set count = 3",
        "delete from version_refs",
        "update audit set action = 'nothing'",
        "delete from audit",
        "truncate audit",
    ] {
        let e = sqlx::raw_sql(sql).execute(&api.pool).await.unwrap_err();
        let db = e.as_database_error().unwrap();
        assert_eq!(db.code().as_deref(), Some("P0001"), "{sql}: {db}");
        assert!(db.message().contains("write-once"), "{sql}: {db}");
    }
    let n: i64 = sqlx::query_scalar("select count(*) from versions")
        .fetch_one(&api.pool)
        .await
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn locking_a_version_starts_a_branch_and_anyone_carries_on_an_unlocked_one() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let id = item.summary.id;
    let v1 = item.summary.latest;
    let branch = |name: &str| NewBranch {
        item: id,
        id: BranchId::new(),
        name: name.into(),
        from: v1,
    };

    let lighter = api.m::<m::StartBranch>(&w.cal, branch("Lighter")).await;
    assert_eq!((lighter.from, lighter.head), (Some(v1), v1));
    assert_eq!(lighter.lock.as_ref().unwrap().user.name, "Cal");
    for (name, code) in [
        ("Lighter", ErrorCode::Conflict),
        ("main", ErrorCode::Invalid),
        (" Main ", ErrorCode::Invalid),
        (" ", ErrorCode::Invalid),
    ] {
        let e = api.m_err::<m::StartBranch>(&w.cal, branch(name)).await;
        assert_eq!(e.code, code, "{name}");
    }
    let e = api.m_err::<m::StartBranch>(&w.dee, branch("Mine")).await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    // one person, two branches of one item
    let stiffer = api.m::<m::StartBranch>(&w.cal, branch("Stiffer")).await;
    let b2 = api
        .m::<m::CommitVersion>(&w.cal, next(lighter.id, v1, manifest("Bracket"), 2, false))
        .await;
    assert_eq!((b2.number, b2.branch, b2.parent), (2, lighter.id, Some(v1)));
    let s3 = api
        .m::<m::CommitVersion>(&w.cal, next(stiffer.id, v1, manifest("Bracket"), 3, true))
        .await;
    let item = api.m::<m::GetItem>(&w.dee, OnItem { item: id }).await;
    assert_eq!(item.summary.latest, s3.id);
    assert_eq!(item.summary.main, None);
    assert_eq!(
        item.summary
            .locks
            .iter()
            .map(|l| l.branch)
            .collect::<Vec<_>>(),
        [stiffer.id]
    );

    // Lighter is unlocked: Bea carries on where Cal left off
    let lock = api
        .m::<m::TakeLock>(&w.bea, OnBranch { branch: lighter.id })
        .await;
    assert_eq!(lock.user.name, "Bea");
    let b4 = api
        .m::<m::CommitVersion>(
            &w.bea,
            next(lighter.id, b2.id, manifest("Bracket"), 4, true),
        )
        .await;
    assert_eq!(b4.parent, Some(b2.id));
    let e = api
        .m_err::<m::TakeLock>(&w.cal, OnBranch { branch: lighter.id })
        .await;
    assert_eq!(e.code, ErrorCode::Locked);

    let item = api.m::<m::GetItem>(&w.dee, OnItem { item: id }).await;
    assert_eq!(
        item.branches
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["first", "Lighter", "Stiffer"]
    );
    let all = api.m::<m::ListVersions>(&w.dee, OnItem { item: id }).await;
    assert_eq!(
        all.iter().map(|v| v.number).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
}

#[tokio::test]
async fn a_lock_is_never_broken_but_its_holder_is_asked_and_who_waits_is_told() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        true,
    )
    .await;
    let first = first_branch(&item).id;
    let on = OnBranch { branch: first };
    // not an admin either, and there is no method to
    let e = api.m_err::<m::ReleaseLock>(&w.admin, on).await;
    assert_eq!(e.code, ErrorCode::Locked);
    let (status, _) = api
        .request(
            Verb::POST,
            "/v1/call/locks.break",
            Some(&w.admin.token),
            Some(json!({"branch": first})),
        )
        .await;
    assert_eq!(status.as_u16(), 404);

    let last = || async {
        let (kind, only): (String, Option<uuid::Uuid>) = sqlx::query_as(
            "select event->>'kind', only_user from events order by seq desc limit 1",
        )
        .fetch_one(&api.pool)
        .await
        .unwrap();
        (kind, only.map(UserId))
    };
    let ask = |message: &str| m::Ask {
        branch: first,
        message: message.into(),
    };
    api.m::<m::AskUnlock>(&w.cal, ask(" Need it for the drawing "))
        .await;
    assert_eq!(
        last().await,
        ("unlock_asked".into(), Some(w.bea.me.user.id))
    );
    api.m::<m::AskCommit>(&w.dee, ask("")).await;
    assert_eq!(
        last().await,
        ("commit_asked".into(), Some(w.bea.me.user.id))
    );
    let e = api.m_err::<m::AskUnlock>(&w.bea, ask("")).await;
    assert_eq!(e.code, ErrorCode::Invalid);
    api.m::<m::WaitUnlock>(&w.dee, on).await;

    // unlocked: Cal (who asked) and Dee (who waited) are told, once
    api.m::<m::ReleaseLock>(&w.bea, on).await;
    let told: Vec<(Option<uuid::Uuid>,)> = sqlx::query_as(
        "select only_user from events where event->>'kind' = 'wait_over' order by only_user",
    )
    .fetch_all(&api.pool)
    .await
    .unwrap();
    let mut want = vec![Some(w.cal.me.user.id.0), Some(w.dee.me.user.id.0)];
    want.sort();
    assert_eq!(told.into_iter().map(|t| t.0).collect::<Vec<_>>(), want);
    // waiting on an unlocked branch is told at once; asking finds nobody
    api.m::<m::WaitUnlock>(&w.cal, on).await;
    assert_eq!(last().await, ("wait_over".into(), Some(w.cal.me.user.id)));
    let e = api.m_err::<m::AskCommit>(&w.cal, ask("")).await;
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn where_used_lists_the_heads_that_use_an_item() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let dee = &w.dee;
    let s = &w.bea;
    let pin = add_item(api, s, w.project, ItemKind::Part, manifest("Pin"), false).await;
    let plate = add_item(api, s, w.project, ItemKind::Part, manifest("Plate"), false).await;
    let uses = |item: &Item, count: u32, follows: bool, kind: RefKind| Reference {
        sets: vec![],
        item: item.summary.id,
        version: item.summary.latest,
        follows: follows.then(|| Follow::Branch(first_branch(item).id)),
        kind,
        count,
        in_default: None,
        configurations: vec![],
    };
    let mut hinge_m = manifest("Hinge");
    hinge_m
        .references
        .push(uses(&pin, 4, true, RefKind::Component));
    hinge_m
        .references
        .push(uses(&plate, 2, false, RefKind::Component));
    let hinge = add_item(api, s, w.project, ItemKind::Assembly, hinge_m, true).await;
    let mut drawing_m = manifest("Pin drawing");
    drawing_m
        .references
        .push(uses(&pin, 1, true, RefKind::Model));
    add_item(api, s, w.project, ItemKind::Drawing, drawing_m, false).await;

    let used = |item: &Item| {
        let on = OnItem {
            item: item.summary.id,
        };
        async move { api.m::<m::WhereUsed>(dee, on).await }
    };
    let pin_used = used(&pin).await;
    assert_eq!(
        pin_used
            .iter()
            .map(|u| (
                u.title.as_str(),
                u.kind,
                u.reference.kind,
                u.reference.count
            ))
            .collect::<Vec<_>>(),
        [
            ("Hinge", ItemKind::Assembly, RefKind::Component, 4),
            ("Pin drawing", ItemKind::Drawing, RefKind::Model, 1)
        ]
    );
    assert_eq!(
        pin_used[0].reference.follows,
        Some(Follow::Branch(first_branch(&pin).id))
    );
    let plate_used = used(&plate).await;
    assert_eq!(plate_used.len(), 1);
    assert_eq!(plate_used[0].reference.follows, None);

    // what a version may not reference
    let hinge_main = first_branch(&hinge).id;
    let bad: [Box<Change<'_, Manifest>>; 4] = [
        Box::new(|m| {
            m.references
                .push(uses(&hinge, 1, false, RefKind::Component))
        }),
        Box::new(|m| {
            let mut r = uses(&pin, 1, false, RefKind::Component);
            r.version = VersionId::new();
            m.references.push(r)
        }),
        Box::new(|m| {
            let mut r = uses(&pin, 1, false, RefKind::Component);
            r.follows = Some(Follow::Branch(first_branch(&plate).id));
            m.references.push(r)
        }),
        Box::new(|m| {
            m.references.push(uses(&pin, 1, false, RefKind::Component));
            m.references.push(uses(&pin, 1, false, RefKind::Component));
        }),
    ];
    for f in bad {
        let mut man = manifest("Hinge");
        f(&mut man);
        let e = api
            .m_err::<m::CommitVersion>(s, next(hinge_main, hinge.summary.latest, man, 2, true))
            .await;
        assert_eq!(e.code, ErrorCode::Invalid, "{}", e.message);
    }

    // the hinge's next version drops the pin: only heads count
    let mut man = manifest("Hinge");
    man.references
        .push(uses(&plate, 2, false, RefKind::Component));
    api.m::<m::CommitVersion>(s, next(hinge_main, hinge.summary.latest, man, 2, false))
        .await;
    let pin_used = used(&pin).await;
    assert_eq!(
        pin_used
            .iter()
            .map(|u| u.title.as_str())
            .collect::<Vec<_>>(),
        ["Pin drawing"]
    );
}

#[tokio::test]
async fn search_finds_titles_part_numbers_and_properties() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let dee = &w.dee;
    let s = &w.bea;
    let mut bracket = manifest("Bracket");
    bracket.part_number = Some("BRK-100".into());
    add_item(api, s, w.project, ItemKind::Part, bracket, false).await;
    let mut housing = manifest("Pump Housing");
    housing.part_number = Some("PH-200".into());
    housing
        .properties
        .insert("material".into(), "Aluminium 6061".into());
    add_item(api, s, w.project, ItemKind::Part, housing, false).await;
    add_item(
        api,
        s,
        w.project,
        ItemKind::Drawing,
        manifest("Bracket drawing"),
        false,
    )
    .await;

    let titles = |q: Option<&str>, kind: Option<ItemKind>| {
        let query = m::ItemQuery {
            project: w.project,
            q: q.map(str::to_string),
            kind,
            offset: 0,
        };
        async move {
            api.m::<m::ListItems>(dee, query)
                .await
                .into_iter()
                .map(|i| i.title)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        titles(None, None).await,
        ["Bracket", "Bracket drawing", "Pump Housing"]
    );
    let mut found = titles(Some("brack"), None).await;
    found.sort();
    assert_eq!(found, ["Bracket", "Bracket drawing"]);
    assert_eq!(
        titles(Some("brack"), Some(ItemKind::Part)).await,
        ["Bracket"]
    );
    assert_eq!(titles(Some("ph-2"), None).await, ["Pump Housing"]);
    assert_eq!(titles(Some("6061"), None).await, ["Pump Housing"]);
    assert!(titles(Some("100%"), None).await.is_empty());
    let e = api
        .err(
            Verb::POST,
            "/v1/call/items.list",
            Some(&w.dee.token),
            json!({"project": w.project, "kind": "widget"}),
        )
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
}

#[tokio::test]
async fn a_copy_is_a_new_item_that_says_what_it_came_from() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let original = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let mut copy = new_item(w.project, ItemKind::Part, manifest("Bracket, long"), false);
    copy.copied_from = Some(original.summary.latest);
    let copy = api.m::<m::AddItem>(&w.cal, copy).await;
    assert_ne!(copy.summary.id, original.summary.id);
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: copy.summary.latest,
            },
        )
        .await;
    assert_eq!(v.copied_from, Some(original.summary.latest));
    assert_eq!(v.number, 1);
}

#[tokio::test]
async fn a_viewer_sees_but_does_not_edit_and_nonsense_is_refused_plainly() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    api.m::<m::GetItem>(
        &w.dee,
        OnItem {
            item: item.summary.id,
        },
    )
    .await;
    let e = api
        .m_err::<m::TakeLock>(
            &w.dee,
            OnBranch {
                branch: first_branch(&item).id,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let token = Some(w.dee.token.as_str());
    for (path, body, code) in [
        ("/v1/nothing-here", None, ErrorCode::NotFound),
        // a method the server lacks: another version of the API
        ("/v1/call/nothing.here", None, ErrorCode::NoMethod),
        (
            "/v1/call/items.get",
            Some(json!({"item": "not-an-id"})),
            ErrorCode::Invalid,
        ),
        ("/v1/call/items.get", None, ErrorCode::Invalid),
    ] {
        let (status, value) = api.request(Verb::POST, path, token, body).await;
        assert_eq!(status.as_u16(), code.status(), "{path}: {value}");
        assert_eq!(value["code"], json!(code), "{path}: {value}");
    }
}

#[tokio::test]
async fn the_store_asks_which_versions_are_unknown_and_bad_files_are_told() {
    let Some(w) = world().await else { return };
    let item = add_item(
        &w.api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let known = item.summary.latest;
    let stray = VersionId::new();
    let unknown = w
        .api
        .m::<m::UnknownVersions>(
            &w.dee,
            m::Versions {
                versions: vec![known, stray],
            },
        )
        .await;
    assert_eq!(unknown, vec![stray]);
    // anyone in the org may ask: an id says nothing
    let eve = user(&w.api, &w.admin, "Eve", None).await;
    let unknown = w
        .api
        .m::<m::UnknownVersions>(
            &eve,
            m::Versions {
                versions: vec![known],
            },
        )
        .await;
    assert!(unknown.is_empty());
    let e = w
        .api
        .m_err::<m::UnknownVersions>(
            &eve,
            m::Versions {
                versions: (0..=m::UNKNOWN_MAX).map(|_| VersionId::new()).collect(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);

    // a viewer who found it bad says so; someone outside the project cannot
    w.api
        .m::<m::ReportBadFile>(&w.dee, OnVersion { version: known })
        .await;
    let (kind, device): (String, String) = sqlx::query_as(
        "select event->>'kind', event->'device'->>'name' from events order by seq desc limit 1",
    )
    .fetch_one(&w.api.pool)
    .await
    .unwrap();
    assert_eq!(
        (kind.as_str(), device.as_str()),
        ("file_bad", "Dee's computer")
    );
    let e = w
        .api
        .m_err::<m::ReportBadFile>(&eve, OnVersion { version: known })
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    w.api
        .m::<m::ReportPutBack>(&w.bea, OnVersion { version: known })
        .await;
    let e = w
        .api
        .m_err::<m::ReportPutBack>(&w.bea, OnVersion { version: stray })
        .await;
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn an_item_says_who_added_it_and_when_it_last_changed() {
    let Some(w) = world().await else { return };
    let it = add_item(
        &w.api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Impeller"),
        false,
    )
    .await;
    assert!(it.summary.changed_at > 0);
    assert_eq!(
        it.summary.created_by.as_ref().map(|u| u.name.as_str()),
        Some("Bea")
    );
    assert!(!it.summary.in_review);
    let listed = w
        .api
        .m::<m::ListItems>(
            &w.dee,
            m::ItemQuery {
                project: w.project,
                q: None,
                kind: None,
                offset: 0,
            },
        )
        .await;
    assert_eq!(listed[0].changed_at, it.summary.changed_at);
    assert_eq!(listed[0].created_by, it.summary.created_by);
    // folders went with bookmarks: nothing files an
    // item, and an app that still would is told it speaks another API
    let e = w
        .api
        .err(
            Verb::POST,
            "/v1/call/items.move",
            Some(&w.cal.token),
            json!({"item": it.summary.id, "folder": "Housing"}),
        )
        .await;
    assert_eq!(e.code, ErrorCode::NoMethod);
}

/// The org's members as its admins see them: where each works and as
/// what, when last seen; a role set across their projects, the projects
/// changed, an org admin made and the last one kept.
#[tokio::test]
async fn an_admin_sets_a_members_role_and_projects_across_the_org() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let other = api
        .m::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Conveyor".into(),
            },
        )
        .await
        .id;
    let e = api.m_err::<m::OrgMembers>(&w.bea, NoParams {}).await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let all = api.m::<m::OrgMembers>(&w.admin, NoParams {}).await;
    let bea = all.iter().find(|x| x.user.name == "Bea").unwrap();
    assert_eq!(
        bea.projects,
        [ProjectRole {
            project: w.project,
            role: Role::Editor
        }]
    );
    assert!(bea.last_seen.is_some(), "Bea signed in");
    // someone invited who never signed in
    let fay = api
        .m::<m::AddUser>(
            &w.admin,
            NewUser {
                email: "fay@example.com".into(),
                name: "Fay".into(),
                password: PASSWORD.into(),
                admin: false,
            },
        )
        .await;
    let all = api.m::<m::OrgMembers>(&w.admin, NoParams {}).await;
    let f = all.iter().find(|x| x.user.id == fay.id).unwrap();
    assert!(f.last_seen.is_none() && f.projects.is_empty());

    // Bea approves, in both projects
    let b = api
        .m::<m::SetOrgMember>(
            &w.admin,
            SetOrgMember {
                user: w.bea.me.user.id,
                role: Some(Role::Approver),
                projects: Some(vec![w.project, other]),
            },
        )
        .await;
    assert_eq!(b.projects.len(), 2);
    assert!(b.projects.iter().all(|p| p.role == Role::Approver));
    let mine = api.m::<m::ListProjects>(&w.bea, NoParams {}).await;
    assert_eq!(mine.len(), 2);
    // out of the first: only the other left, her role kept
    let b = api
        .m::<m::SetOrgMember>(
            &w.admin,
            SetOrgMember {
                user: w.bea.me.user.id,
                role: None,
                projects: Some(vec![other]),
            },
        )
        .await;
    assert_eq!(
        b.projects,
        [ProjectRole {
            project: other,
            role: Role::Approver
        }]
    );
    let e = api
        .m_err::<m::ListItems>(
            &w.bea,
            m::ItemQuery {
                project: w.project,
                q: None,
                kind: None,
                offset: 0,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);

    // an org admin made, and the last admin kept
    let c = api
        .m::<m::SetOrgMember>(
            &w.admin,
            SetOrgMember {
                user: w.cal.me.user.id,
                role: Some(Role::Admin),
                projects: None,
            },
        )
        .await;
    assert!(c.user.admin);
    // Cal takes the first admin's away; the last admin keeps theirs
    api.m::<m::SetOrgMember>(
        &w.cal,
        SetOrgMember {
            user: w.admin.me.user.id,
            role: Some(Role::Editor),
            projects: None,
        },
    )
    .await;
    let e = api
        .m_err::<m::SetOrgMember>(
            &w.cal,
            SetOrgMember {
                user: w.cal.me.user.id,
                role: Some(Role::Editor),
                projects: None,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);

    // a project's admin takes someone out of it
    api.m::<m::RemoveMember>(
        &w.cal,
        RemoveMember {
            project: w.project,
            user: w.dee.me.user.id,
        },
    )
    .await;
    let members = api
        .m::<m::ListMembers>(&w.cal, m::OnProject { project: w.project })
        .await;
    assert!(members.iter().all(|x| x.user.name != "Dee"));
}

/// Someone holding a lock in a project is not taken out of it: a lock is
/// never broken, so it would stay locked for good; once let go, they are.
#[tokio::test]
async fn a_lock_holder_is_not_taken_out_of_a_project() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        true,
    )
    .await;
    let remove = RemoveMember {
        project: w.project,
        user: w.bea.me.user.id,
    };
    let e = api.m_err::<m::RemoveMember>(&w.admin, remove).await;
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(e.message.contains("Bracket"), "{}", e.message);
    api.m::<m::ReleaseLock>(
        &w.bea,
        OnBranch {
            branch: first_branch(&item).id,
        },
    )
    .await;
    api.m::<m::RemoveMember>(&w.admin, remove).await;
}
