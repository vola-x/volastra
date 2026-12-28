//! The organisation's bend tables end to end on a real Postgres: kept
//! once, read by everyone in it, each save a revision; only its admins change them.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, NoParams};
use pdm_protocol::*;
use std::time::Duration;

fn body(name: &str, k: f64) -> BendTableBody {
    BendTableBody {
        name: name.into(),
        source: "Test bends on press 2".into(),
        between: BendTableBetween::Straight,
        rows: vec![BendTableRow {
            thickness: 0.0,
            r_over_t: 1.0,
            k,
        }],
    }
}

fn new_table(name: &str, k: f64) -> SaveBendTable {
    SaveBendTable {
        id: BendTableId::new(),
        based_on: None,
        body: body(name, k),
    }
}

#[tokio::test]
async fn everyone_in_the_organisation_reads_what_an_admin_saves() {
    let Some(w) = world().await else { return };
    let none = w.api.m::<m::ListBendTables>(&w.bea, NoParams {}).await;
    assert!(none.is_empty());
    let t = new_table("Press 2 5052", 0.42);
    let saved = w.api.m::<m::SaveBendTableMethod>(&w.admin, t.clone()).await;
    assert_eq!(saved.id, t.id);
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.body, t.body);
    assert_eq!(saved.by.as_ref().map(|u| u.id), Some(w.admin.me.user.id));
    // anyone at all in the organisation, whichever projects they are in or not
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    for s in [&w.bea, &w.dee, &eli] {
        let list = w.api.m::<m::ListBendTables>(s, NoParams {}).await;
        assert_eq!(list, std::slice::from_ref(&saved));
    }
}

#[tokio::test]
async fn only_an_admin_changes_them() {
    let Some(w) = world().await else { return };
    let e = w
        .api
        .m_err::<m::SaveBendTableMethod>(&w.bea, new_table("Mine", 0.4))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let t = new_table("Press 2", 0.4);
    w.api.m::<m::SaveBendTableMethod>(&w.admin, t.clone()).await;
    let e = w
        .api
        .m_err::<m::DeleteBendTable>(&w.bea, OnBendTable { table: t.id })
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(
        w.api
            .m::<m::ListBendTables>(&w.bea, NoParams {})
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn each_save_is_a_revision_and_a_stale_one_is_refused() {
    let Some(w) = world().await else { return };
    let t = new_table("Press 2", 0.40);
    w.api.m::<m::SaveBendTableMethod>(&w.admin, t.clone()).await;
    let next = |based_on, k| SaveBendTable {
        id: t.id,
        based_on: Some(based_on),
        body: body("Press 2", k),
    };
    let two = w
        .api
        .m::<m::SaveBendTableMethod>(&w.admin, next(1, 0.41))
        .await;
    assert_eq!(two.revision, 2);
    assert_eq!(two.body.rows[0].k, 0.41);
    // someone else's save from revision 1 would lose that: refused, and it says so
    let e = w
        .api
        .m_err::<m::SaveBendTableMethod>(&w.admin, next(1, 0.5))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(e.message.contains("the latest is 2"), "{}", e.message);
    // the same figures again are no new revision
    let same = w
        .api
        .m::<m::SaveBendTableMethod>(&w.admin, next(2, 0.41))
        .await;
    assert_eq!(same, two);
    // every revision is kept: a part names the one it took
    let kept: i64 =
        sqlx::query_scalar("select count(*) from bend_table_revisions where table_id = $1")
            .bind(t.id.0)
            .fetch_one(&w.api.pool)
            .await
            .unwrap();
    assert_eq!(kept, 2);
    // and write once, whatever asks
    let changed = sqlx::query("update bend_table_revisions set revision = 9")
        .execute(&w.api.pool)
        .await;
    assert!(changed.is_err());
}

#[tokio::test]
async fn a_name_is_held_once_until_its_table_goes() {
    let Some(w) = world().await else { return };
    let t = new_table("Press 2", 0.40);
    w.api.m::<m::SaveBendTableMethod>(&w.admin, t.clone()).await;
    let e = w
        .api
        .m_err::<m::SaveBendTableMethod>(&w.admin, new_table("PRESS 2", 0.5))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    w.api
        .m::<m::DeleteBendTable>(&w.admin, OnBendTable { table: t.id })
        .await;
    assert!(
        w.api
            .m::<m::ListBendTables>(&w.bea, NoParams {})
            .await
            .is_empty()
    );
    // its name is free again, its revisions kept
    w.api
        .m::<m::SaveBendTableMethod>(&w.admin, new_table("Press 2", 0.5))
        .await;
    let kept: i64 =
        sqlx::query_scalar("select count(*) from bend_table_revisions where table_id = $1")
            .bind(t.id.0)
            .fetch_one(&w.api.pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    // and a deleted table takes no more
    let e = w
        .api
        .m_err::<m::SaveBendTableMethod>(
            &w.admin,
            SaveBendTable {
                id: t.id,
                based_on: Some(1),
                body: body("Press 3", 0.4),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_table_that_could_not_be_read_is_refused() {
    let Some(w) = world().await else { return };
    let mut bad = new_table("Bad", 0.4);
    bad.body.rows[0].k = 1.4;
    let e = w.api.m_err::<m::SaveBendTableMethod>(&w.admin, bad).await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let mut unordered = new_table("Bad", 0.4);
    unordered.body.rows.insert(
        0,
        BendTableRow {
            thickness: 0.0,
            r_over_t: 2.0,
            k: 0.4,
        },
    );
    let e = w
        .api
        .m_err::<m::SaveBendTableMethod>(&w.admin, unordered)
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
}

#[tokio::test]
async fn every_connection_hears_a_change() {
    let Some(w) = world().await else { return };
    let addr = w.api.serve().await;
    // Eli is in no project at all: a table is the organisation's
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    let mut eli = Conn::open(&addr, &eli, None).await;
    let t = new_table("Press 2", 0.40);
    w.api.m::<m::SaveBendTableMethod>(&w.admin, t.clone()).await;
    let heard = eli.event().await;
    assert_eq!(heard.event, Event::BendTablesChanged { table: t.id });
    assert_eq!(heard.project, None);
    w.api
        .m::<m::DeleteBendTable>(&w.admin, OnBendTable { table: t.id })
        .await;
    let heard = eli.event().await;
    assert_eq!(heard.event, Event::BendTablesChanged { table: t.id });
    assert!(eli.quiet_for(Duration::from_millis(300)).await);
}
