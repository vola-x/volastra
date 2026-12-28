//! The organisation's property templates end to end on a real Postgres, kept as its bend tables are: once, read by everyone in
//! it, each save a revision kept for good; only its admins change them.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, NoParams};
use pdm_protocol::*;

fn body(name: &str, finish: &str) -> PropertyTemplateBody {
    PropertyTemplateBody {
        name: name.into(),
        properties: vec![
            TemplatePropertyDef {
                name: "Part number".into(),
                required: true,
                ..Default::default()
            },
            TemplatePropertyDef {
                name: "Finish".into(),
                kind: serde_json::json!({"type": "choice", "choices": ["Plain", "Anodised"]}),
                required: true,
                starts: finish.into(),
            },
        ],
    }
}

fn new_template(name: &str) -> SavePropertyTemplate {
    SavePropertyTemplate {
        id: PropertyTemplateId::new(),
        based_on: None,
        body: body(name, "Plain"),
    }
}

#[tokio::test]
async fn everyone_reads_what_an_admin_saves_and_only_an_admin_changes_them() {
    let Some(w) = world().await else { return };
    assert!(
        w.api
            .m::<m::ListPropertyTemplates>(&w.bea, NoParams {})
            .await
            .is_empty()
    );
    let t = new_template("Machined");
    let saved = w
        .api
        .m::<m::SavePropertyTemplateMethod>(&w.admin, t.clone())
        .await;
    assert_eq!((saved.id, saved.revision), (t.id, 1));
    assert_eq!(saved.body, t.body);
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    for s in [&w.bea, &eli] {
        let list = w.api.m::<m::ListPropertyTemplates>(s, NoParams {}).await;
        assert_eq!(list, std::slice::from_ref(&saved));
    }
    let e = w
        .api
        .m_err::<m::SavePropertyTemplateMethod>(&w.bea, new_template("Mine"))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let e = w
        .api
        .m_err::<m::DeletePropertyTemplate>(&w.bea, OnPropertyTemplate { template: t.id })
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn each_save_is_a_revision_a_stale_one_refused_and_a_deleted_one_kept() {
    let Some(w) = world().await else { return };
    let t = new_template("Machined");
    w.api
        .m::<m::SavePropertyTemplateMethod>(&w.admin, t.clone())
        .await;
    let next = |based_on, finish: &str| SavePropertyTemplate {
        id: t.id,
        based_on: Some(based_on),
        body: body("Machined", finish),
    };
    let two = w
        .api
        .m::<m::SavePropertyTemplateMethod>(&w.admin, next(1, "Anodised"))
        .await;
    assert_eq!(two.revision, 2);
    let e = w
        .api
        .m_err::<m::SavePropertyTemplateMethod>(&w.admin, next(1, "Plain"))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(e.message.contains("the latest is 2"), "{}", e.message);
    // the same again: no new revision
    let same = w
        .api
        .m::<m::SavePropertyTemplateMethod>(&w.admin, next(2, "Anodised"))
        .await;
    assert_eq!(same, two);
    // a name once, whatever its case
    let e = w
        .api
        .m_err::<m::SavePropertyTemplateMethod>(&w.admin, new_template("MACHINED"))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    // one with no name: refused
    let mut bad = new_template("Bad");
    bad.body.properties[1].name = " ".into();
    let e = w
        .api
        .m_err::<m::SavePropertyTemplateMethod>(&w.admin, bad)
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    // deleted: off the list, its revisions kept for the models naming them
    w.api
        .m::<m::DeletePropertyTemplate>(&w.admin, OnPropertyTemplate { template: t.id })
        .await;
    assert!(
        w.api
            .m::<m::ListPropertyTemplates>(&w.bea, NoParams {})
            .await
            .is_empty()
    );
    let kept: i64 = sqlx::query_scalar(
        "select count(*) from property_template_revisions where template_id = $1",
    )
    .bind(t.id.0)
    .fetch_one(&w.api.pool)
    .await
    .unwrap();
    assert_eq!(kept, 2);
    let changed = sqlx::query("update property_template_revisions set revision = 9")
        .execute(&w.api.pool)
        .await;
    assert!(changed.is_err(), "write once");
}

#[tokio::test]
async fn every_connection_hears_a_change() {
    let Some(w) = world().await else { return };
    let addr = w.api.serve().await;
    let eli = user(&w.api, &w.admin, "Eli", None).await;
    let mut eli = Conn::open(&addr, &eli, None).await;
    let t = new_template("Machined");
    w.api
        .m::<m::SavePropertyTemplateMethod>(&w.admin, t.clone())
        .await;
    let heard = eli.event().await;
    assert_eq!(
        heard.event,
        Event::PropertyTemplatesChanged { template: t.id }
    );
    assert_eq!(heard.project, None);
}
