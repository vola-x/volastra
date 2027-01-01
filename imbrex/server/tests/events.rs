//! The WebSocket end to end, on a live local server over a real Postgres:
//! events heard by whoever may hear them and nobody else, in order, what a
//! connection missed told when it comes back, calls answered by number, a
//! computer signed out cut off.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, NoParams, OnBranch, OnDevice};
use pdm_protocol::wire::ServerFrame;
use pdm_protocol::*;
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(400);

#[tokio::test]
async fn a_lock_taken_is_heard_in_its_project_and_nowhere_else() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let eli = user(api, &w.admin, "Eli", None).await;
    let mut cal = Conn::open(&addr, &w.cal, None).await;
    let mut dee = Conn::open(&addr, &w.dee, None).await;
    let mut ada = Conn::open(&addr, &w.admin, None).await;
    let mut out = Conn::open(&addr, &eli, None).await;

    let item = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    let first = first_branch(&item).id;
    api.m::<m::TakeLock>(&w.bea, OnBranch { branch: first })
        .await;

    for c in [&mut cal, &mut dee, &mut ada] {
        let added = c.event().await;
        match &added.event {
            Event::ItemAdded { item: i } => assert_eq!(i.title, "Bracket"),
            other => panic!("expected the item added, heard {other:?}"),
        }
        assert_eq!(added.project, Some(w.project));
        assert_eq!(added.by.as_ref().unwrap().name, "Bea");
        let taken = c.event().await;
        match &taken.event {
            Event::LockTaken { item: i, lock } => {
                assert_eq!(*i, item.summary.id);
                assert_eq!(lock.user.name, "Bea");
                assert_eq!(lock.branch, first);
            }
            other => panic!("expected the lock taken, heard {other:?}"),
        }
        assert!(taken.seq > added.seq);
    }
    // Eli, in no project, hears nothing of it; the org's own news he does
    assert!(out.quiet_for(QUIET).await);
    user(api, &w.admin, "Fay", None).await;
    match out.event().await.event {
        Event::UserAdded { user } => assert_eq!(user.name, "Fay"),
        other => panic!("expected Fay added, heard {other:?}"),
    }
}

#[tokio::test]
async fn an_update_is_told_to_everyone_and_asked_for_by_admins_alone() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    // in no project, and told all the same
    let eli = user(api, &w.admin, "Eli", None).await;
    let mut out = Conn::open(&addr, &eli, None).await;
    let to = || UpdateTo {
        to: "99.0.0".into(),
    };
    for refused in [
        api.m_err::<m::StartUpdate>(&w.bea, to()).await,
        api.m_err::<m::AnnounceUpdate>(&w.bea, to()).await,
    ] {
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    // this server has no updater beside it
    let none = api.m_err::<m::StartUpdate>(&w.admin, to()).await;
    assert_eq!(none.code, ErrorCode::Conflict);
    assert!(out.quiet_for(QUIET).await);

    api.m::<m::AnnounceUpdate>(&w.admin, to()).await;
    // one who connects while it runs hears of it too
    let mut late = Conn::open(&addr, &w.cal, None).await;
    for c in [&mut out, &mut late] {
        match c.frame().await {
            Some(ServerFrame::Updating(u)) => {
                assert!(u.running() && u.by_hand);
                assert_eq!(u.to, "99.0.0");
            }
            other => panic!("expected the update, heard {other:?}"),
        }
    }
}

#[tokio::test]
async fn calls_over_the_websocket_are_answered_by_number() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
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
    let mut cal = Conn::open(&addr, &w.cal, None).await;

    let me = cal.call::<m::GetMe>(NoParams {}).await.unwrap();
    assert_eq!(me.user.name, "Cal");
    let e = cal
        .call::<m::TakeLock>(OnBranch { branch: first })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Locked);
    assert_eq!(e.lock.unwrap().user.name, "Bea");

    // two calls before either answer: each answered by its number
    let a = cal.send::<m::ListUsers>(&NoParams {}).await;
    let b = cal
        .send::<m::GetItem>(&m::OnItem {
            item: item.summary.id,
        })
        .await;
    let item_back = cal.answer(b).await.unwrap();
    assert_eq!(item_back["summary"]["title"], "Bracket");
    let users = cal.answer(a).await.unwrap();
    assert_eq!(users.as_array().unwrap().len(), 4);

    // what is not a call
    cal.send_text(r#"{"type": "call", "id": 77, "method": "nothing.here"}"#.into())
        .await;
    assert_eq!(cal.answer(77).await.unwrap_err().code, ErrorCode::NoMethod);
    cal.send_text("not json".into()).await;
    assert_eq!(cal.answer(0).await.unwrap_err().code, ErrorCode::Invalid);
    cal.send_text(r#"{"type": "shout", "id": 78}"#.into()).await;
    assert_eq!(cal.answer(78).await.unwrap_err().code, ErrorCode::Invalid);

    // a change made over the WebSocket is heard on it too
    api.m::<m::ReleaseLock>(&w.bea, OnBranch { branch: first })
        .await;
    assert!(matches!(
        cal.event().await.event,
        Event::LockReleased { .. }
    ));
    let lock = cal
        .call::<m::TakeLock>(OnBranch { branch: first })
        .await
        .unwrap();
    assert_eq!(lock.user.name, "Cal");
    match cal.event().await.event {
        Event::LockTaken { lock, .. } => assert_eq!(lock.user.name, "Cal"),
        other => panic!("expected Cal's lock, heard {other:?}"),
    }
}

#[tokio::test]
async fn a_connection_that_comes_back_hears_what_it_missed_in_order() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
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
    let cal = Conn::open(&addr, &w.cal, None).await;
    let seen = cal.welcome;
    drop(cal);

    // while Cal is away: two versions, the lock let go with the second
    let v2 = api
        .m::<m::CommitVersion>(
            &w.bea,
            next(first, item.summary.latest, manifest("Bracket"), 2, true),
        )
        .await;
    api.m::<m::CommitVersion>(&w.bea, next(first, v2.id, manifest("Bracket"), 3, false))
        .await;

    let mut cal = Conn::open(&addr, &w.cal, Some(seen)).await;
    assert!(cal.welcome > seen);
    let mut missed = Vec::new();
    for _ in 0..3 {
        missed.push(cal.event().await);
    }
    let numbers: Vec<_> = missed
        .iter()
        .map(|h| match &h.event {
            Event::VersionAdded { number, .. } => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, [Some(2), Some(3), None]);
    assert!(matches!(missed[2].event, Event::LockReleased { .. }));
    assert!(missed.windows(2).all(|p| p[0].seq < p[1].seq));
    assert_eq!(missed[2].seq, cal.welcome);
    // then what happens from now on
    assert!(cal.quiet_for(QUIET).await);
    // a refusal is no event
    let e = api
        .m_err::<m::TakeLock>(&w.dee, OnBranch { branch: first })
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    api.m::<m::TakeLock>(&w.cal, OnBranch { branch: first })
        .await;
    let now = cal.event().await;
    assert!(matches!(now.event, Event::LockTaken { .. }));
    assert!(now.seq > missed[2].seq);

    // coming back from the latest: nothing to catch up
    let mut again = Conn::open(&addr, &w.cal, Some(now.seq)).await;
    assert!(again.quiet_for(QUIET).await);
}

#[tokio::test]
async fn a_computer_signed_out_is_told_and_cut_off() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let bea2 = sign_in(api, "bea@example.com", "Bea's desktop").await;
    let mut laptop = Conn::open(&addr, &w.bea, None).await;
    let mut desktop = Conn::open(&addr, &bea2, None).await;
    let mut cal = Conn::open(&addr, &w.cal, None).await;

    api.m::<m::RevokeDevice>(
        &bea2,
        OnDevice {
            device: w.bea.me.device.id,
        },
    )
    .await;
    for c in [&mut laptop, &mut desktop] {
        match c.event().await.event {
            Event::DeviceRevoked { user, device } => {
                assert_eq!(user, w.bea.me.user.id);
                assert_eq!(device, w.bea.me.device.id);
            }
            other => panic!("expected the laptop signed out, heard {other:?}"),
        }
    }
    assert!(
        laptop.closes().await,
        "the signed-out laptop's connection ends"
    );
    // the desktop goes on; Cal never heard of it
    let item = add_item(
        api,
        &w.cal,
        w.project,
        ItemKind::Part,
        manifest("Plate"),
        false,
    )
    .await;
    assert!(matches!(
        desktop.event().await.event,
        Event::ItemAdded { .. }
    ));
    match cal.event().await.event {
        Event::ItemAdded { item: i } => assert_eq!(i.id, item.summary.id),
        other => panic!("Cal hears only the item, not {other:?}"),
    }
    // and the laptop cannot come back
    let e = api.m_err::<m::GetMe>(&w.bea, NoParams {}).await;
    assert_eq!(e.code, ErrorCode::Unauthorised);
}

#[tokio::test]
async fn being_put_in_a_project_is_heard_at_once_and_so_is_what_follows() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let eli = user(api, &w.admin, "Eli", None).await;
    let mut out = Conn::open(&addr, &eli, None).await;
    api.m::<m::SetRole>(
        &w.admin,
        SetRole {
            project: w.project,
            user: eli.me.user.id,
            role: Role::Viewer,
        },
    )
    .await;
    match out.event().await.event {
        Event::MemberSet { project, member } => {
            assert_eq!(project, w.project);
            assert_eq!(
                (member.user.name.as_str(), member.role),
                ("Eli", Role::Viewer)
            );
        }
        other => panic!("expected Eli put in, heard {other:?}"),
    }
    add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    assert!(matches!(out.event().await.event, Event::ItemAdded { .. }));
}

#[tokio::test]
async fn events_are_numbered_in_the_order_they_happened() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let mut ada = Conn::open(&addr, &w.admin, None).await;
    // many changes at once, from two people
    let items = futures::future::join_all((0..12).map(|i| {
        let s = if i % 2 == 0 { &w.bea } else { &w.cal };
        add_item(
            api,
            s,
            w.project,
            ItemKind::Part,
            manifest(&format!("Part {i}")),
            true,
        )
    }))
    .await;
    // each item added and its lock taken: 24 events, rising, each item's
    // lock after its adding
    let mut heard = Vec::new();
    for _ in 0..items.len() * 2 {
        heard.push(ada.event().await);
    }
    assert!(heard.windows(2).all(|p| p[0].seq < p[1].seq));
    for item in &items {
        let at = |kind: &str| {
            heard
                .iter()
                .position(|h| match (&h.event, kind) {
                    (Event::ItemAdded { item: i }, "added") => i.id == item.summary.id,
                    (Event::LockTaken { item: i, .. }, "lock") => *i == item.summary.id,
                    _ => false,
                })
                .unwrap()
        };
        assert!(at("added") < at("lock"));
    }
    // and the table agrees with what was heard
    let seqs: Vec<i64> = sqlx::query_scalar("select seq from events order by seq")
        .fetch_all(&api.pool)
        .await
        .unwrap();
    let tail: Vec<u64> = seqs[seqs.len() - heard.len()..]
        .iter()
        .map(|s| *s as u64)
        .collect();
    assert_eq!(tail, heard.iter().map(|h| h.seq).collect::<Vec<_>>());
}

#[tokio::test]
async fn an_admin_made_a_member_again_stops_hearing_projects_not_theirs() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let eli = user(api, &w.admin, "Eli", None).await;
    let set = |role: Role| SetOrgMember {
        user: eli.me.user.id,
        role: Some(role),
        projects: None,
    };
    api.m::<m::SetOrgMember>(&w.admin, set(Role::Admin)).await;
    let eli = sign_in(api, &eli.me.user.email, "Eli's laptop").await;
    let mut out = Conn::open(&addr, &eli, None).await;
    api.m::<m::SetOrgMember>(&w.admin, set(Role::Editor)).await;
    match out.event().await.event {
        Event::UserChanged { user, admin } => {
            assert_eq!(user.name, "Eli");
            assert!(!admin);
        }
        other => panic!("expected Eli's change, heard {other:?}"),
    }
    // not in the project: nothing of it heard any more
    add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Bracket"),
        false,
    )
    .await;
    assert!(out.quiet_for(QUIET).await, "a project not theirs");
}
