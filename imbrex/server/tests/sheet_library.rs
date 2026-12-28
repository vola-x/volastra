//! The organisation's sheet templates end to end on a real Postgres: kept once, read by everyone in it, each save a revision; only its
//! admins change them. As its bend tables are.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, NoParams};
use pdm_protocol::*;
use std::time::Duration;

fn content(kind: SheetLibraryKind, title: &str) -> String {
    match kind {
        SheetLibraryKind::Template => format!(
            r#"{{ "kind": "sheet_template", "version": 1, "template": {{ "title": "{title}" }} }}"#
        ),
    }
}

fn body(kind: SheetLibraryKind, name: &str, title: &str) -> SheetLibraryBody {
    SheetLibraryBody {
        kind,
        name: name.into(),
        description: "The title block every project uses".into(),
        content: content(kind, title),
    }
}

fn new_entry(kind: SheetLibraryKind, name: &str) -> SaveSheetLibraryEntry {
    SaveSheetLibraryEntry {
        id: SheetLibraryId::new(),
        based_on: None,
        body: body(kind, name, name),
    }
}

#[tokio::test]
async fn everyone_in_the_organisation_reads_what_an_admin_saves() {
    let Some(w) = world().await else { return };
    let none = w.api.m::<m::ListSheetLibrary>(&w.bea, NoParams {}).await;
    assert!(none.is_empty());
    let t = new_entry(SheetLibraryKind::Template, "Acme machined");
    let f = new_entry(SheetLibraryKind::Template, "Acme A-size");
    let saved_t = w
        .api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, t.clone())
        .await;
    let saved_f = w
        .api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, f.clone())
        .await;
    assert_eq!((saved_f.id, saved_f.revision), (f.id, 1));
    assert_eq!(saved_f.body, f.body);
    assert_eq!(saved_f.by.as_ref().map(|u| u.id), Some(w.admin.me.user.id));
    // anyone at all in the organisation, by name
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    for s in [&w.bea, &w.dee, &eli] {
        let list = w.api.m::<m::ListSheetLibrary>(s, NoParams {}).await;
        assert_eq!(list, vec![saved_f.clone(), saved_t.clone()]);
    }
}

#[tokio::test]
async fn only_an_admin_changes_them() {
    let Some(w) = world().await else { return };
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(&w.bea, new_entry(SheetLibraryKind::Template, "Mine"))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let f = new_entry(SheetLibraryKind::Template, "Acme");
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, f.clone())
        .await;
    let e = w
        .api
        .m_err::<m::DeleteSheetLibraryEntry>(&w.bea, OnSheetLibraryEntry { entry: f.id })
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(
        w.api
            .m::<m::ListSheetLibrary>(&w.bea, NoParams {})
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn each_save_is_a_revision_and_a_stale_one_is_refused() {
    let Some(w) = world().await else { return };
    let f = new_entry(SheetLibraryKind::Template, "Acme");
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, f.clone())
        .await;
    let next = |based_on, title: &str| SaveSheetLibraryEntry {
        id: f.id,
        based_on: Some(based_on),
        body: body(SheetLibraryKind::Template, "Acme", title),
    };
    let two = w
        .api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, next(1, "Acme, new logo"))
        .await;
    assert_eq!(two.revision, 2);
    assert!(two.body.content.contains("new logo"));
    // someone else's save from revision 1 would lose that: refused, and it says so
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(&w.admin, next(1, "Acme, old"))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(e.message.contains("the latest is 2"), "{}", e.message);
    // the same content again is no new revision
    let same = w
        .api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, next(2, "Acme, new logo"))
        .await;
    assert_eq!(same, two);
    // every revision is kept: a drawing names the one it took
    let kept: i64 =
        sqlx::query_scalar("select count(*) from sheet_library_revisions where entry_id = $1")
            .bind(f.id.0)
            .fetch_one(&w.api.pool)
            .await
            .unwrap();
    assert_eq!(kept, 2);
    // and write once, whatever asks
    let changed = sqlx::query("update sheet_library_revisions set revision = 9")
        .execute(&w.api.pool)
        .await;
    assert!(changed.is_err());
}

#[tokio::test]
async fn a_name_is_held_once_until_its_entry_goes() {
    let Some(w) = world().await else { return };
    let f = new_entry(SheetLibraryKind::Template, "Acme");
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, f.clone())
        .await;
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(&w.admin, new_entry(SheetLibraryKind::Template, "ACME"))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, new_entry(SheetLibraryKind::Template, "Other"))
        .await;
    w.api
        .m::<m::DeleteSheetLibraryEntry>(&w.admin, OnSheetLibraryEntry { entry: f.id })
        .await;
    let list = w.api.m::<m::ListSheetLibrary>(&w.bea, NoParams {}).await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].body.name, "Other");
    // its name is free again, its revisions kept
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, new_entry(SheetLibraryKind::Template, "Acme"))
        .await;
    let kept: i64 =
        sqlx::query_scalar("select count(*) from sheet_library_revisions where entry_id = $1")
            .bind(f.id.0)
            .fetch_one(&w.api.pool)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    // and a deleted entry takes no more
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(
            &w.admin,
            SaveSheetLibraryEntry {
                id: f.id,
                based_on: Some(1),
                body: body(SheetLibraryKind::Template, "Acme 2", "Acme 2"),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn what_is_not_a_file_of_its_kind_is_refused() {
    let Some(w) = world().await else { return };
    let mut wrong = new_entry(SheetLibraryKind::Template, "Wrong");
    wrong.body.content = r#"{ "kind": "sheet_format", "version": 1, "format": {} }"#.to_owned();
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(&w.admin, wrong)
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let mut junk = new_entry(SheetLibraryKind::Template, "Junk");
    junk.body.content = "not json".into();
    let e = w
        .api
        .m_err::<m::SaveSheetLibraryMethod>(&w.admin, junk)
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
}

#[tokio::test]
async fn every_connection_hears_a_change() {
    let Some(w) = world().await else { return };
    let addr = w.api.serve().await;
    // Eli is in no project at all: a template is the organisation's
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    let mut eli = Conn::open(&addr, &eli, None).await;
    let f = new_entry(SheetLibraryKind::Template, "Acme");
    w.api
        .m::<m::SaveSheetLibraryMethod>(&w.admin, f.clone())
        .await;
    let heard = eli.event().await;
    assert_eq!(heard.event, Event::SheetLibraryChanged { entry: f.id });
    assert_eq!(heard.project, None);
    w.api
        .m::<m::DeleteSheetLibraryEntry>(&w.admin, OnSheetLibraryEntry { entry: f.id })
        .await;
    let heard = eli.event().await;
    assert_eq!(heard.event, Event::SheetLibraryChanged { entry: f.id });
    assert!(eli.quiet_for(Duration::from_millis(300)).await);
}
