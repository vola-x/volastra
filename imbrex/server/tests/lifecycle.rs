//! The lifecycle end to end on a real Postgres: settings, planning a
//! release, releasing, review (approvers, rejection), revisions and their
//! schemes, obsolete, and what the database refuses to change.

mod common;

use common::*;
use pdm_protocol::methods::{self as m, MaybeProject, OnBranch, OnItem, OnVersion};
use pdm_protocol::*;
use std::collections::BTreeMap;

/// A drawing of a pump: the pump follows its housing's branch and uses its
/// shaft pinned, twice; the drawing follows the pump.
struct Product {
    shaft: Item,
    housing: Item,
    pump: Item,
    drawing: Item,
}

async fn product(w: &World) -> Product {
    let (api, s, p) = (&w.api, &w.bea, w.project);
    let shaft = add_item(api, s, p, ItemKind::Part, manifest("Shaft"), false).await;
    let housing = add_item(api, s, p, ItemKind::Part, manifest("Housing"), false).await;
    let mut pm = manifest("Pump");
    pm.references.push(Reference {
        sets: vec![],
        item: housing.summary.id,
        version: housing.summary.latest,
        follows: Some(Follow::Branch(first_branch(&housing).id)),
        kind: RefKind::Component,
        count: 1,
        in_default: None,
        configurations: vec![],
    });
    pm.references.push(Reference {
        sets: vec![],
        item: shaft.summary.id,
        version: shaft.summary.latest,
        follows: None,
        kind: RefKind::Component,
        count: 2,
        in_default: None,
        configurations: vec![],
    });
    let pump = add_item(api, s, p, ItemKind::Assembly, pm, false).await;
    let mut dm = manifest("Pump drawing");
    dm.references.push(Reference {
        sets: vec![],
        item: pump.summary.id,
        version: pump.summary.latest,
        follows: Some(Follow::Branch(first_branch(&pump).id)),
        kind: RefKind::Model,
        count: 1,
        in_default: None,
        configurations: vec![],
    });
    let drawing = add_item(api, s, p, ItemKind::Drawing, dm, false).await;
    Product {
        shaft,
        housing,
        pump,
        drawing,
    }
}

fn at(item: &Item) -> At {
    At {
        item: item.summary.id,
        version: item.summary.latest,
    }
}

async fn plan(w: &World, s: &Session, level: Level, picked: &[At]) -> Plan {
    w.api
        .m::<m::PlanRelease>(
            s,
            PlanRelease {
                project: w.project,
                level,
                items: picked.to_vec(),
            },
        )
        .await
}

fn lines_of(plan: &Plan) -> Vec<Line> {
    plan.lines
        .iter()
        .map(|l| Line {
            item: l.item,
            version: l.version,
            revision: None,
            raise: None,
            message: None,
        })
        .collect()
}

fn submit_of(w: &World, level: Level, lines: Vec<Line>) -> SubmitRelease {
    SubmitRelease {
        id: ReleaseId::new(),
        project: w.project,
        level,
        lines,
        message: "For the first batch".into(),
    }
}

/// Plans and submits what the plan holds.
async fn release(w: &World, s: &Session, level: Level, picked: &[At]) -> Release {
    let plan = plan(w, s, level, picked).await;
    w.api
        .m::<m::SubmitRelease>(s, submit_of(w, level, lines_of(&plan)))
        .await
}

/// Title → what it becomes (none: stays).
fn becomes(plan: &Plan) -> BTreeMap<String, Option<String>> {
    plan.lines
        .iter()
        .map(|l| (l.title.clone(), l.becomes.clone()))
        .collect()
}

/// Title → its revision in the release, and whether it stayed.
fn revisions(r: &Release) -> BTreeMap<String, (String, bool)> {
    r.lines
        .iter()
        .map(|l| (l.title.clone(), (l.revision.clone(), l.stays)))
        .collect()
}

fn map<const N: usize, V: Clone>(pairs: [(&str, V); N]) -> BTreeMap<String, V> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

/// The releases waiting for `s`'s approval.
async fn waiting(api: &Api, s: &Session) -> Vec<Release> {
    let q = ReleaseQuery {
        waiting_for_me: true,
        ..Default::default()
    };
    api.m::<m::ListReleases>(s, q).await
}

async fn approval_needed(w: &World, approvers: u32) {
    let mut l = Lifecycle::default();
    l.approval.production = Approval {
        needed: true,
        approvers,
        by: Role::Approver,
    };
    w.api.m::<m::SetOrgSettings>(&w.admin, l).await;
}

#[tokio::test]
async fn releasing_names_each_item_and_everything_it_uses_its_next_revision() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let p = product(&w).await;

    let first = plan(&w, &w.bea, Level::Production, &[at(&p.drawing)]).await;
    assert_eq!(
        becomes(&first),
        map([
            ("Housing", Some("A".to_string())),
            ("Pump", Some("A".into())),
            ("Pump drawing", Some("A".into())),
            ("Shaft", Some("A".into())),
        ])
    );
    assert!(
        first
            .lines
            .iter()
            .all(|l| l.problems.is_empty() && l.now.is_none())
    );
    assert!(!first.approval.needed);

    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&first)))
        .await;
    assert_eq!(r.state, ReleaseState::Released);
    assert_eq!(r.approvers_needed, 0);
    assert!(r.lines.iter().all(|l| l.revision == "A" && !l.stays));
    // what each uses, frozen at the exact version
    let uses: Vec<_> = r
        .uses
        .iter()
        .map(|u| (u.item, u.uses, u.version, u.count))
        .collect();
    assert!(uses.contains(&(
        p.pump.summary.id,
        p.shaft.summary.id,
        p.shaft.summary.latest,
        2
    )));
    assert!(uses.contains(&(
        p.drawing.summary.id,
        p.pump.summary.id,
        p.pump.summary.latest,
        1
    )));
    assert_eq!(uses.len(), 3);

    // the versions and items say so
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: p.housing.summary.latest,
            },
        )
        .await;
    assert_eq!(v.revisions.len(), 1);
    assert_eq!(
        (v.revisions[0].level, v.revisions[0].label.as_str()),
        (Level::Production, "A")
    );
    assert_eq!(v.in_review, None);
    let item = api
        .m::<m::GetItem>(
            &w.dee,
            OnItem {
                item: p.housing.summary.id,
            },
        )
        .await;
    assert_eq!(item.summary.revision.unwrap().label, "A");

    // released again as it is: everything stays
    let same = plan(&w, &w.bea, Level::Production, &[at(&p.drawing)]).await;
    assert!(same.lines.iter().all(|l| l.becomes.is_none()));
    assert_eq!(same.lines[0].now.as_ref().unwrap().label, "A");

    // the housing moves on: it, the pump that follows it (same version) and
    // the drawing that follows the pump are revised; the pinned shaft stays
    let first = first_branch(&p.housing).id;
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    api.m::<m::CommitVersion>(
        &w.bea,
        next(
            first,
            p.housing.summary.latest,
            manifest("Housing"),
            2,
            false,
        ),
    )
    .await;
    let second = plan(&w, &w.bea, Level::Production, &[at(&p.drawing)]).await;
    assert_eq!(
        becomes(&second),
        map([
            ("Housing", Some("B".to_string())),
            ("Pump", Some("B".into())),
            ("Pump drawing", Some("B".into())),
            ("Shaft", None),
        ])
    );
    let r2 = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&second)))
        .await;
    assert_eq!(
        revisions(&r2),
        map([
            ("Housing", ("B".to_string(), false)),
            ("Pump", ("B".into(), false)),
            ("Pump drawing", ("B".into(), false)),
            ("Shaft", ("A".into(), true)),
        ])
    );
    let pump_revs = api
        .m::<m::ListRevisions>(
            &w.dee,
            OnItem {
                item: p.pump.summary.id,
            },
        )
        .await;
    assert_eq!(
        pump_revs
            .iter()
            .map(|r| (r.label.as_str(), r.version))
            .collect::<Vec<_>>(),
        [("A", p.pump.summary.latest), ("B", p.pump.summary.latest)]
    );
}

/// A released assembly's components are what they were at its release, whatever
/// uses it: in the bill of what follows its
/// main or pins it, and in a release of that, which leaves it as it is. What
/// follows its branch goes on with it, and picking it releases it anew.
#[tokio::test]
async fn a_released_assembly_holds_what_it_was_released_with_wherever_it_is_used() {
    let Some(w) = world().await else { return };
    let (api, s) = (&w.api, &w.bea);
    let p = product(&w).await;
    release(&w, s, Level::Production, &[at(&p.pump)]).await;
    // a later draft of the housing, which the pump's file follows
    let first = first_branch(&p.housing).id;
    api.m::<m::TakeLock>(s, m::OnBranch { branch: first }).await;
    let latest = p.housing.summary.latest;
    api.m::<m::CommitVersion>(s, next(first, latest, manifest("Housing"), 2, false))
        .await;

    let branch = Follow::Branch(first_branch(&p.pump).id);
    for (name, follows, housing) in [
        ("On main", Some(Follow::Main), 1),
        ("Pinned", None, 1),
        ("On its branch", Some(branch), 2),
    ] {
        let mut rm = manifest(name);
        rm.references.push(Reference {
            sets: vec![],
            item: p.pump.summary.id,
            version: p.pump.summary.latest,
            follows,
            kind: RefKind::Component,
            count: 1,
            in_default: None,
            configurations: vec![],
        });
        let rig = add_item(api, s, w.project, ItemKind::Assembly, rm, false).await;
        let opens = BomQuery {
            version: rig.summary.latest,
            versions: BomVersions::Opens,
        };
        let bill = api.m::<m::GetBom>(s, opens).await;
        let lines: Vec<_> = (bill.lines.iter())
            .map(|l| (l.depth, l.title.as_str(), l.number))
            .collect();
        assert_eq!(
            lines,
            [(0, "Pump", 1), (1, "Housing", housing), (1, "Shaft", 1)],
            "{name}"
        );
        let planned = plan(&w, s, Level::Production, &[at(&rig)]).await;
        let now = (housing == 2).then(|| "B".to_string());
        assert_eq!(
            becomes(&planned),
            map([
                (name, Some("A".to_string())),
                ("Pump", now.clone()),
                ("Housing", now),
                ("Shaft", None),
            ]),
            "{name}"
        );
        assert!(planned.lines.iter().all(|l| l.problems.is_empty()));
        let with = plan(&w, s, Level::Production, &[at(&rig), at(&p.pump)]).await;
        assert_eq!(becomes(&with)["Pump"].as_deref(), Some("B"), "{name}");
        assert_eq!(becomes(&with)["Housing"].as_deref(), Some("B"), "{name}");
        // released as planned, the pump keeps its revision and what it holds
        if housing == 1 {
            let lines = lines_of(&planned);
            let r = api
                .m::<m::SubmitRelease>(s, submit_of(&w, Level::Production, lines))
                .await;
            assert_eq!(revisions(&r)["Pump"], ("A".to_string(), true), "{name}");
            assert_eq!(revisions(&r)["Housing"], ("A".to_string(), true), "{name}");
        }
    }
}

/// The same where what it follows is another item's main, released again since:
/// a release of what uses it leaves both as they were, and is taken.
#[tokio::test]
async fn a_released_assembly_keeps_the_main_it_was_released_with() {
    let Some(w) = world().await else { return };
    let (api, s) = (&w.api, &w.bea);
    let on_main = |of: &Item| Reference {
        sets: vec![],
        item: of.summary.id,
        version: of.summary.latest,
        follows: Some(Follow::Main),
        kind: RefKind::Component,
        count: 1,
        in_default: None,
        configurations: vec![],
    };
    let gear = add_item(api, s, w.project, ItemKind::Part, manifest("Gear"), false).await;
    release(&w, s, Level::Production, &[at(&gear)]).await;
    let mut bm = manifest("Gearbox");
    bm.references.push(on_main(&gear));
    let gearbox = add_item(api, s, w.project, ItemKind::Assembly, bm, false).await;
    release(&w, s, Level::Production, &[at(&gearbox)]).await;
    let first = first_branch(&gear).id;
    api.m::<m::TakeLock>(s, m::OnBranch { branch: first }).await;
    let after = next(first, gear.summary.latest, manifest("Gear"), 2, false);
    let newer = api.m::<m::CommitVersion>(s, after).await;
    let newer = At {
        item: gear.summary.id,
        version: newer.id,
    };
    release(&w, s, Level::Production, &[newer]).await;

    let mut rm = manifest("Drive");
    rm.references.push(on_main(&gearbox));
    let drive = add_item(api, s, w.project, ItemKind::Assembly, rm, false).await;
    let r = release(&w, s, Level::Production, &[at(&drive)]).await;
    assert_eq!(
        revisions(&r),
        map([
            ("Drive", ("A".to_string(), false)),
            ("Gearbox", ("A".into(), true)),
            ("Gear", ("A".into(), true)),
        ])
    );
    // one that follows main itself is still held to main as it is now
    let mut lines = lines_of(&plan(&w, s, Level::Production, &[at(&drive), at(&gearbox)]).await);
    for l in lines.iter_mut().filter(|l| l.item == gear.summary.id) {
        assert_eq!(l.version, newer.version);
    }
    let mut lm = manifest("Lathe");
    lm.references.push(on_main(&gear));
    let lathe = add_item(api, s, w.project, ItemKind::Assembly, lm, false).await;
    lines = lines_of(&plan(&w, s, Level::Production, &[at(&lathe)]).await);
    for l in lines.iter_mut().filter(|l| l.item == gear.summary.id) {
        l.version = gear.summary.latest;
    }
    let e = api
        .m_err::<m::SubmitRelease>(s, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict, "{}", e.message);
}

#[tokio::test]
async fn a_release_holds_everything_it_uses_and_production_uses_production_only() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let p = product(&w).await;
    let proto = release(&w, &w.bea, Level::Prototype, &[at(&p.shaft)]).await;
    assert_eq!(
        revisions(&proto),
        map([("Shaft", ("P1".to_string(), false))])
    );
    let again = release(&w, &w.bea, Level::Prototype, &[at(&p.shaft)]).await;
    assert_eq!(
        revisions(&again),
        map([("Shaft", ("P1".to_string(), true))])
    );

    let plan = plan(&w, &w.bea, Level::Production, &[at(&p.pump)]).await;
    let shaft = plan.lines.iter().find(|l| l.title == "Shaft").unwrap();
    assert_eq!(
        shaft.problems,
        [Problem::OnlyPrototype { label: "P1".into() }]
    );
    assert_eq!(shaft.becomes.as_deref(), Some("A"));
    assert!(shaft.problems.iter().all(|p| !p.blocks()));

    // leaving out what it uses, or another version of it
    let mut lines = lines_of(&plan);
    lines.retain(|l| l.item != p.shaft.summary.id);
    let e = api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    assert!(e.message.contains("Pump uses Shaft"), "{}", e.message);
    let first = first_branch(&p.shaft).id;
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    let v2 = api
        .m::<m::CommitVersion>(
            &w.bea,
            next(first, p.shaft.summary.latest, manifest("Shaft"), 2, false),
        )
        .await;
    let mut lines = lines_of(&plan);
    for l in &mut lines {
        if l.item == p.shaft.summary.id {
            l.version = v2.id;
        }
    }
    let e = api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid, "{}", e.message);

    // as planned: the shaft gets A beside its P1
    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&plan)))
        .await;
    assert_eq!(revisions(&r)["Shaft"], ("A".to_string(), false));
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: p.shaft.summary.latest,
            },
        )
        .await;
    let labels: Vec<_> = v.revisions.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["P1", "A"]);
    // the viewer may not release
    let e = api
        .m_err::<m::PlanRelease>(
            &w.dee,
            PlanRelease {
                project: w.project,
                level: Level::Prototype,
                items: vec![at(&p.shaft)],
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn where_a_level_asks_for_approval_the_release_waits_for_its_approvers() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    let ian = user(api, &w.admin, "Ian", Some((w.project, Role::Approver))).await;
    approval_needed(&w, 2).await;
    let p = product(&w).await;

    let plan_ = plan(&w, &w.bea, Level::Production, &[at(&p.pump)]).await;
    assert_eq!(
        plan_.approval,
        Approval {
            needed: true,
            approvers: 2,
            by: Role::Approver,
        }
    );
    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&plan_)))
        .await;
    assert_eq!(r.state, ReleaseState::InReview);
    assert_eq!(r.approvers_needed, 2);
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: p.shaft.summary.latest,
            },
        )
        .await;
    assert_eq!(v.in_review, Some(r.id));
    assert!(v.revisions.is_empty());

    // what it holds is in no other release meanwhile
    let blocked = plan(&w, &w.cal, Level::Prototype, &[at(&p.shaft)]).await;
    assert!(
        blocked.lines[0]
            .problems
            .contains(&Problem::InReview { release: r.id })
    );
    let e = api
        .m_err::<m::SubmitRelease>(&w.cal, submit_of(&w, Level::Prototype, lines_of(&blocked)))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);

    // who may approve
    let on = OnRelease { release: r.id };
    assert_eq!(waiting(api, &rae).await.len(), 1);
    assert!(waiting(api, &w.bea).await.is_empty());
    for (s, code) in [
        (&w.bea, ErrorCode::Forbidden),
        (&w.cal, ErrorCode::Forbidden),
    ] {
        assert_eq!(api.m_err::<m::ApproveRelease>(s, on).await.code, code);
    }
    let one = api.m::<m::ApproveRelease>(&rae, on).await;
    assert_eq!(one.state, ReleaseState::InReview);
    assert_eq!(one.approvals.len(), 1);
    assert_eq!(
        api.m_err::<m::ApproveRelease>(&rae, on).await.code,
        ErrorCode::Conflict
    );
    assert!(waiting(api, &rae).await.is_empty());
    assert_eq!(waiting(api, &ian).await.len(), 1);
    let done = api.m::<m::ApproveRelease>(&ian, on).await;
    assert_eq!(done.state, ReleaseState::Released);
    assert!(done.decided_at.is_some());
    assert_eq!(
        done.approvals
            .iter()
            .map(|a| a.by.name.as_str())
            .collect::<Vec<_>>(),
        ["Rae", "Ian"]
    );
    assert!(done.lines.iter().all(|l| l.revision == "A"));
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: p.shaft.summary.latest,
            },
        )
        .await;
    assert_eq!(v.in_review, None);
    assert_eq!(v.revisions[0].label, "A");
    assert_eq!(
        api.m_err::<m::ApproveRelease>(&w.admin, on).await.code,
        ErrorCode::Conflict
    );
    // prototypes still need none
    let proto = release(&w, &w.bea, Level::Prototype, &[at(&p.drawing)]).await;
    assert_eq!(proto.state, ReleaseState::Released);
}

#[tokio::test]
async fn a_rejected_release_leaves_everything_draft() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    approval_needed(&w, 1).await;
    let p = product(&w).await;
    let r = release(&w, &w.bea, Level::Production, &[at(&p.pump)]).await;
    let e = api
        .m_err::<m::RejectRelease>(
            &rae,
            Reject {
                release: r.id,
                comment: "  ".into(),
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let rejected = api
        .m::<m::RejectRelease>(
            &rae,
            Reject {
                release: r.id,
                comment: "The wall is under 4 mm at the flange".into(),
            },
        )
        .await;
    assert_eq!(rejected.state, ReleaseState::Rejected);
    let why = rejected.rejection.unwrap();
    assert_eq!(
        (why.by.name.as_str(), why.comment.as_str()),
        ("Rae", "The wall is under 4 mm at the flange")
    );
    assert_eq!(
        api.m_err::<m::ApproveRelease>(&rae, OnRelease { release: r.id })
            .await
            .code,
        ErrorCode::Conflict
    );
    let item = api
        .m::<m::GetItem>(
            &w.dee,
            OnItem {
                item: p.pump.summary.id,
            },
        )
        .await;
    assert_eq!(item.summary.revision, None);
    // and it may be released again
    let again = release(&w, &w.bea, Level::Production, &[at(&p.pump)]).await;
    assert_eq!(again.state, ReleaseState::InReview);
    let mine = api
        .m::<m::ListReleases>(
            &w.bea,
            ReleaseQuery {
                submitted_by_me: true,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        mine.iter().map(|r| r.state).collect::<Vec<_>>(),
        [ReleaseState::InReview, ReleaseState::Rejected]
    );
}

#[tokio::test]
async fn schemes_name_revisions_and_refuse_the_ones_that_do_not_fit() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    // who sets what
    let e = api
        .m_err::<m::SetOrgSettings>(&w.bea, Lifecycle::default())
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    let mut bad = Lifecycle::default();
    bad.approval.production = Approval {
        needed: true,
        approvers: 0,
        by: Role::Approver,
    };
    assert_eq!(
        api.m_err::<m::SetOrgSettings>(&w.admin, bad).await.code,
        ErrorCode::Invalid
    );
    let mut overrides = Overrides::default();
    overrides.schemes.production.drawing = Some(RevisionScheme::numbers(""));
    overrides.schemes.production.part = Some(RevisionScheme::free_text());
    let mut dotted = RevisionScheme::dotted();
    dotted.raise = Raise::Minor;
    overrides.schemes.production.assembly = Some(dotted);
    let mut before = RevisionScheme::numbers("P");
    before.before_production = true;
    overrides.schemes.prototype.drawing = Some(before);
    let view = api
        .m::<m::SetProjectSettings>(
            &w.admin,
            ProjectSettings {
                project: w.project,
                overrides: overrides.clone(),
            },
        )
        .await;
    assert_eq!(view.overrides.as_ref(), Some(&overrides));
    assert_eq!(
        view.effective.schemes.production.drawing.style,
        RevisionStyle::Numbers
    );
    assert_eq!(
        view.org.schemes.production.drawing.style,
        RevisionStyle::Letters
    );
    let read = api
        .m::<m::GetSettings>(
            &w.dee,
            MaybeProject {
                project: Some(w.project),
            },
        )
        .await;
    assert_eq!(read, view);

    let p = product(&w).await;
    // the drawing's prototypes count before its first production revision
    let proto = release(&w, &w.bea, Level::Prototype, &[at(&p.drawing)]).await;
    assert_eq!(revisions(&proto)["Pump drawing"].0, "1-P1");
    // free-text parts need their label
    let plan_ = plan(&w, &w.bea, Level::Production, &[at(&p.drawing)]).await;
    let parts: Vec<_> = plan_
        .lines
        .iter()
        .filter(|l| l.kind == ItemKind::Part)
        .collect();
    // (released as prototypes with the drawing, and free text here)
    assert!(parts.iter().all(|l| {
        l.becomes.is_none()
            && l.problems.contains(&Problem::NeedsLabel)
            && l.problems
                .iter()
                .any(|p| matches!(p, Problem::OnlyPrototype { .. }))
    }));
    let e = api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&plan_)))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    let mut lines = lines_of(&plan_);
    for l in &mut lines {
        if l.item == p.shaft.summary.id {
            l.revision = Some("Shaft-01".into());
        } else if l.item == p.housing.summary.id {
            l.revision = Some("Housing-01".into());
        }
    }
    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(
        revisions(&r),
        map([
            ("Housing", ("Housing-01".to_string(), false)),
            ("Pump", ("1.0.0".into(), false)),
            ("Pump drawing", ("1".into(), false)),
            ("Shaft", ("Shaft-01".into(), false)),
        ])
    );

    // the pump moves on: dotted raises minor unless told; numbers only go up
    let first = first_branch(&p.pump).id;
    let item = api
        .m::<m::GetItem>(
            &w.bea,
            OnItem {
                item: p.pump.summary.id,
            },
        )
        .await;
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    let mut pm = manifest("Pump");
    pm.references = api
        .m::<m::GetVersion>(
            &w.bea,
            OnVersion {
                version: item.summary.latest,
            },
        )
        .await
        .manifest
        .references;
    let v2 = api
        .m::<m::CommitVersion>(&w.bea, next(first, item.summary.latest, pm, 2, false))
        .await;
    let picked = [At {
        item: p.pump.summary.id,
        version: v2.id,
    }];
    let plan_ = plan(&w, &w.bea, Level::Production, &picked).await;
    let pump = plan_.lines.iter().find(|l| l.title == "Pump").unwrap();
    assert_eq!(pump.becomes.as_deref(), Some("1.1.0"));
    let mut lines = lines_of(&plan_);
    lines[0].raise = Some(Raise::Major);
    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(revisions(&r)["Pump"].0, "2.0.0");
    // a drawing label typed lower than the last is refused
    let first = first_branch(&p.drawing).id;
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    let mut dm = manifest("Pump drawing");
    dm.references.push(Reference {
        sets: vec![],
        item: p.pump.summary.id,
        version: v2.id,
        follows: None,
        kind: RefKind::Model,
        count: 1,
        in_default: None,
        configurations: vec![],
    });
    let d2 = api
        .m::<m::CommitVersion>(&w.bea, next(first, p.drawing.summary.latest, dm, 2, false))
        .await;
    let picked = [At {
        item: p.drawing.summary.id,
        version: d2.id,
    }];
    let plan_ = plan(&w, &w.bea, Level::Production, &picked).await;
    let mut lines = lines_of(&plan_);
    for l in &mut lines {
        if l.item == p.drawing.summary.id {
            l.revision = Some("0".into());
        }
    }
    let e = api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines.clone()))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    assert!(
        e.message.contains("must be later than the last one"),
        "{}",
        e.message
    );
    for l in &mut lines {
        if l.item == p.drawing.summary.id {
            l.revision = Some("5".into());
        }
    }
    let r = api
        .m::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines))
        .await;
    assert_eq!(revisions(&r)["Pump drawing"].0, "5");
}

#[tokio::test]
async fn obsolete_is_final_and_asks_what_releasing_asks() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let p = product(&w).await;
    release(&w, &w.bea, Level::Production, &[at(&p.shaft)]).await;
    let obsolete = || Obsolete {
        item: p.shaft.summary.id,
        level: Level::Production,
        revision: "A".into(),
        reason: "Wrong bearing seat".into(),
    };
    assert_eq!(
        api.m_err::<m::MakeObsolete>(&w.dee, obsolete()).await.code,
        ErrorCode::Forbidden
    );
    let gone = api.m::<m::MakeObsolete>(&w.cal, obsolete()).await;
    assert!(gone.obsolete);
    assert_eq!(
        api.m_err::<m::MakeObsolete>(&w.cal, obsolete()).await.code,
        ErrorCode::Conflict
    );
    let mut missing = obsolete();
    missing.revision = "B".into();
    assert_eq!(
        api.m_err::<m::MakeObsolete>(&w.cal, missing).await.code,
        ErrorCode::NotFound
    );
    let v = api
        .m::<m::GetVersion>(
            &w.dee,
            OnVersion {
                version: p.shaft.summary.latest,
            },
        )
        .await;
    assert!(v.revisions[0].obsolete);
    // where production needs approval, an approver makes it obsolete
    approval_needed(&w, 1).await;
    release(&w, &w.bea, Level::Prototype, &[at(&p.housing)]).await;
    let mut proto = obsolete();
    proto.item = p.housing.summary.id;
    proto.level = Level::Prototype;
    proto.revision = "P1".into();
    api.m::<m::MakeObsolete>(&w.cal, proto).await;
}

#[tokio::test]
async fn decided_releases_and_revisions_cannot_be_changed_even_from_sql() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    let p = product(&w).await;
    release(&w, &w.bea, Level::Production, &[at(&p.pump)]).await;
    approval_needed(&w, 1).await;
    let proto = release(&w, &w.bea, Level::Prototype, &[at(&p.drawing)]).await;
    assert_eq!(
        proto.state,
        ReleaseState::Released,
        "prototypes need no approval"
    );
    let waiting = release(&w, &w.cal, Level::Production, &[at(&p.drawing)]).await;
    api.m::<m::ApproveRelease>(
        &rae,
        OnRelease {
            release: waiting.id,
        },
    )
    .await;
    api.m::<m::MakeObsolete>(
        &rae,
        Obsolete {
            item: p.shaft.summary.id,
            level: Level::Production,
            revision: "A".into(),
            reason: String::new(),
        },
    )
    .await;
    for sql in [
        "update releases set message = 'rewritten'",
        "update releases set state = 'rejected' where state = 'released'",
        "delete from releases",
        "update release_lines set revision = 'Z'",
        "delete from release_uses",
        "delete from revisions",
        "update revisions set label = 'Z'",
        "truncate approvals",
        "delete from obsoletions",
    ] {
        let e = sqlx::raw_sql(sql).execute(&api.pool).await.unwrap_err();
        let db = e.as_database_error().unwrap();
        assert_eq!(db.code().as_deref(), Some("P0001"), "{sql}: {db}");
        assert!(db.message().contains("write-once"), "{sql}: {db}");
    }
}

#[tokio::test]
async fn a_release_is_heard_by_the_project() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let addr = api.serve().await;
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    approval_needed(&w, 1).await;
    let p = product(&w).await;
    let mut dee = Conn::open(&addr, &w.dee, None).await;
    let r = release(&w, &w.bea, Level::Production, &[at(&p.shaft)]).await;
    match dee.event().await.event {
        Event::ReleaseSubmitted {
            release,
            level,
            lines,
            approvers_needed,
        } => {
            assert_eq!(
                (release, level, lines, approvers_needed),
                (r.id, Level::Production, 1, 1)
            );
        }
        other => panic!("expected the release submitted, heard {other:?}"),
    }
    api.m::<m::ApproveRelease>(&rae, OnRelease { release: r.id })
        .await;
    match dee.event().await.event {
        Event::Released {
            release, revisions, ..
        } => {
            assert_eq!(release, r.id);
            assert_eq!(revisions.len(), 1);
            assert_eq!(revisions[0].label, "A");
        }
        other => panic!("expected the release final, heard {other:?}"),
    }
}

#[tokio::test]
async fn main_is_the_production_releases_whatever_branch_they_come_from() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let shaft = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Shaft"),
        false,
    )
    .await;
    let id = shaft.summary.id;
    let first = first_branch(&shaft).id;
    let v1 = shaft.summary.latest;
    let summary = || async {
        api.m::<m::GetItem>(&w.dee, OnItem { item: id })
            .await
            .summary
    };
    let at = |version: VersionId| At { item: id, version };

    let a = release(&w, &w.bea, Level::Production, &[at(v1)]).await;
    assert_eq!(revisions(&a)["Shaft"], ("A".into(), false));
    let main = summary().await.main.unwrap();
    assert_eq!((main.label.as_str(), main.version), ("A", v1));

    // two lines of work from A
    let lighter = api
        .m::<m::StartBranch>(
            &w.cal,
            NewBranch {
                item: id,
                id: BranchId::new(),
                name: "Lighter".into(),
                from: v1,
            },
        )
        .await;
    let v2 = api
        .m::<m::CommitVersion>(&w.cal, next(lighter.id, v1, manifest("Shaft"), 2, false))
        .await;
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    let v3 = api
        .m::<m::CommitVersion>(&w.bea, next(first, v1, manifest("Shaft"), 3, false))
        .await;

    // a prototype stays on its branch: main does not move
    let p = release(&w, &w.cal, Level::Prototype, &[at(v2.id)]).await;
    assert_eq!(revisions(&p)["Shaft"].0, "P1");
    assert_eq!(summary().await.main.unwrap().label, "A");

    let planned = plan(&w, &w.bea, Level::Production, &[at(v3.id)]).await;
    assert_eq!(planned.lines[0].based_on.as_ref().unwrap().label, "A");
    release(&w, &w.bea, Level::Production, &[at(v3.id)]).await;
    assert_eq!(summary().await.main.unwrap().version, v3.id);
    // Lighter, from A, released after B: main's next revision, B left out;
    // what it is based on is said, never a block
    let planned = plan(&w, &w.cal, Level::Production, &[at(v2.id)]).await;
    let line = &planned.lines[0];
    assert_eq!(line.based_on.as_ref().unwrap().label, "A");
    assert_eq!(line.becomes.as_deref(), Some("C"));
    // (it was a prototype: released as production with this, which is no block)
    assert!(
        line.problems.iter().all(|p| !p.blocks()),
        "{:?}",
        line.problems
    );
    release(&w, &w.cal, Level::Production, &[at(v2.id)]).await;
    let main = summary().await.main.unwrap();
    assert_eq!((main.label.as_str(), main.version), ("C", v2.id));
    assert_eq!(
        summary().await.latest,
        v3.id,
        "main is not the latest commit"
    );

    // an assembly follows main; an item with no main cannot be followed so
    let mut am = manifest("Frame");
    am.references.push(Reference {
        sets: vec![],
        item: id,
        version: v2.id,
        follows: Some(Follow::Main),
        kind: RefKind::Component,
        count: 2,
        in_default: None,
        configurations: vec![],
    });
    let frame = add_item(api, &w.bea, w.project, ItemKind::Assembly, am, false).await;
    let bare = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Pin"),
        false,
    )
    .await;
    let mut bad = new_item(w.project, ItemKind::Assembly, manifest("Other"), false);
    bad.first.manifest.references.push(Reference {
        sets: vec![],
        item: bare.summary.id,
        version: bare.summary.latest,
        follows: Some(Follow::Main),
        kind: RefKind::Component,
        count: 1,
        in_default: None,
        configurations: vec![],
    });
    let e = api.m_err::<m::AddItem>(&w.bea, bad).await;
    assert_eq!(e.code, ErrorCode::Invalid, "{}", e.message);
    let used = api.m::<m::WhereUsed>(&w.dee, OnItem { item: id }).await;
    assert_eq!(used[0].reference.follows, Some(Follow::Main));

    // released with the frame, main is C, which stays
    let planned = plan(&w, &w.bea, Level::Production, &[at_item(&frame)]).await;
    let shaft_line = planned.lines.iter().find(|l| l.item == id).unwrap();
    assert_eq!(
        (shaft_line.version, shaft_line.becomes.as_deref()),
        (v2.id, None)
    );
    // released together with a new version of the shaft, main is that one
    api.m::<m::TakeLock>(&w.bea, m::OnBranch { branch: first })
        .await;
    let v5 = api
        .m::<m::CommitVersion>(&w.bea, next(first, v3.id, manifest("Shaft"), 5, false))
        .await;
    let r = release(&w, &w.bea, Level::Production, &[at(v5.id), at_item(&frame)]).await;
    assert_eq!(revisions(&r)["Shaft"], ("D".into(), false));
    assert_eq!(
        r.uses
            .iter()
            .find(|u| u.item == frame.summary.id)
            .unwrap()
            .version,
        v5.id
    );
    assert_eq!(summary().await.main.unwrap().version, v5.id);
}

fn at_item(item: &Item) -> At {
    at(item)
}

/// A final release's outputs: one per kind for each item it revises,
/// listed on the computer that submitted it; claimed, uploaded and done
/// with their file there only; never changed once done; a failed one
/// retried from anywhere.
#[tokio::test]
async fn a_final_release_hands_on_outputs_made_where_it_was_submitted() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let p = product(&w).await;
    let r = release(
        &w,
        &w.bea,
        Level::Prototype,
        &[at(&p.drawing), at(&p.pump), at(&p.housing), at(&p.shaft)],
    )
    .await;
    assert_eq!(r.state, ReleaseState::Released);
    let mine = api
        .m::<m::ListOutputs>(
            &w.bea,
            OutputQuery {
                release: None,
                here: true,
            },
        )
        .await;
    // four items: a STEP each, or the drawing's PDF and DXF, a thumbnail
    // and a large picture each
    assert_eq!(mine.len(), 13);
    assert!(mine.iter().all(|o| o.state == OutputState::Pending));
    let pdfs: Vec<_> = mine.iter().filter(|o| o.kind == OutputKind::Pdf).collect();
    assert_eq!(pdfs.len(), 1);
    assert_eq!(pdfs[0].item, p.drawing.summary.id);
    let dxfs: Vec<_> = mine.iter().filter(|o| o.kind == OutputKind::Dxf).collect();
    assert_eq!(dxfs.len(), 1);
    assert_eq!(dxfs[0].item, p.drawing.summary.id);
    // another of Bea's computers submitted nothing
    let other = sign_in(api, "bea@example.com", "Bea's other computer").await;
    let none = api
        .m::<m::ListOutputs>(
            &other,
            OutputQuery {
                release: None,
                here: true,
            },
        )
        .await;
    assert!(none.is_empty());
    let all = api
        .m::<m::ListOutputs>(
            &w.cal,
            OutputQuery {
                release: Some(r.id),
                here: false,
            },
        )
        .await;
    assert_eq!(all.len(), 13, "anyone in the project sees them");

    let step = mine
        .iter()
        .find(|o| o.kind == OutputKind::Step)
        .unwrap()
        .clone();
    let set = |state: OutputState| SetOutput {
        output: step.id,
        state,
        error: None,
        file: None,
        refuses: false,
    };
    let o = api
        .m::<m::SetOutput>(&w.bea, set(OutputState::Making))
        .await;
    assert!(o.here && o.made_by.as_ref().is_some_and(|u| u.name == "Bea"));
    // only the computer making it moves it on
    let e = api
        .m_err::<m::SetOutput>(&other, set(OutputState::Uploading))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    let e = api
        .m_err::<m::SetOutput>(&w.bea, set(OutputState::Done))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict, "not before it is uploaded");
    api.m::<m::SetOutput>(&w.bea, set(OutputState::Uploading))
        .await;
    let e = api
        .m_err::<m::SetOutput>(&w.bea, set(OutputState::Done))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid, "done takes its file");
    let file = OutputFile {
        name: "Pump.step".into(),
        file: FileRef {
            sha256: "ab".repeat(32),
            size: 1234,
        },
    };
    let done = api
        .m::<m::SetOutput>(
            &w.bea,
            SetOutput {
                file: Some(file.clone()),
                ..set(OutputState::Done)
            },
        )
        .await;
    assert_eq!(done.file, Some(file));
    let e = api
        .m_err::<m::SetOutput>(&w.bea, set(OutputState::Failed))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict, "done is final");

    // a thumbnail fails, and is retried from another computer
    let thumb = mine
        .iter()
        .find(|o| o.kind == OutputKind::Thumbnail)
        .unwrap()
        .id;
    let t = |state: OutputState| SetOutput {
        output: thumb,
        state,
        error: Some("No bodies to draw".into()),
        file: None,
        refuses: false,
    };
    api.m::<m::SetOutput>(&w.bea, t(OutputState::Making)).await;
    let failed = api.m::<m::SetOutput>(&w.bea, t(OutputState::Failed)).await;
    assert_eq!(failed.error.as_deref(), Some("No bodies to draw"));
    let again = api.m::<m::SetOutput>(&other, t(OutputState::Pending)).await;
    assert_eq!(again.state, OutputState::Pending);
    assert!(again.made_by.is_none());
    // pending, only the computer that submitted it may fail it
    let e = api
        .m_err::<m::SetOutput>(&other, t(OutputState::Failed))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    // stopped mid-upload (a crash, a quit): its computer takes it again,
    // another only once it has gone quiet
    api.m::<m::SetOutput>(&w.bea, t(OutputState::Making)).await;
    api.m::<m::SetOutput>(&w.bea, t(OutputState::Uploading))
        .await;
    let e = api
        .m_err::<m::SetOutput>(&other, t(OutputState::Making))
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    let taken = api.m::<m::SetOutput>(&w.bea, t(OutputState::Making)).await;
    assert_eq!(taken.state, OutputState::Making);
    api.m::<m::SetOutput>(&w.bea, t(OutputState::Uploading))
        .await;
    // its file is never named as the version's own records
    for name in [
        "head.json",
        "version.json",
        ".hidden",
        "item.vola.bak",
        "..",
    ] {
        let e = api
            .m_err::<m::SetOutput>(
                &w.bea,
                SetOutput {
                    file: Some(OutputFile {
                        name: name.into(),
                        file: FileRef {
                            sha256: "cd".repeat(32),
                            size: 10,
                        },
                    }),
                    ..t(OutputState::Done)
                },
            )
            .await;
        assert_eq!(e.code, ErrorCode::Invalid, "{name}");
    }
    // a viewer makes none
    let e = api
        .m_err::<m::SetOutput>(&w.dee, t(OutputState::Making))
        .await;
    assert_eq!(e.code, ErrorCode::Forbidden);
    // nor does SQL move one back or change a file
    for sql in [
        "update outputs set state = 'pending' where state = 'done'",
        "update outputs set size = 1 where state = 'done'",
        "update outputs set state = 'done' where state = 'pending'",
        "delete from outputs",
        "truncate outputs",
    ] {
        let e = sqlx::raw_sql(sql).execute(&api.pool).await.unwrap_err();
        let db = e.as_database_error().unwrap();
        assert!(db.message().contains("write-once"), "{sql}: {db}");
    }
}

// ------------------------------------------------------------ item_current

/// What `item_current` (migration 0010) must hold: each item worked out
/// from the tables as the lists did before it, laterals and all.
const AS_WORKED_OUT: &str = "
    select i.id, lv.id as latest_id, lv.created_at as latest_at,
           rv.level as rev_level, rv.label as rev_label, rv.version_id as rev_version,
           rv.release_id as rev_release, rv.at as rev_at,
           exists (select 1 from obsoletions o
                    where o.item_id = rv.item_id and o.level = rv.level
                      and o.label = rv.label) as rev_obsolete,
           mr.label as main_label, mr.version_id as main_version,
           mr.release_id as main_release, mr.at as main_at,
           exists (select 1 from obsoletions o
                    where o.item_id = mr.item_id and o.level = 'production'
                      and o.label = mr.label) as main_obsolete,
           exists (select 1 from release_lines rl join releases rr on rr.id = rl.release_id
                    where rl.item_id = i.id and rr.state = 'in_review') as in_review,
           v.id as shown_id, v.title, v.part_number, v.properties
      from items i
      join lateral (select id, created_at from versions lv
                     where lv.item_id = i.id
                       and not exists (select 1 from branches db
                                        where db.id = lv.branch_id
                                          and db.deleted_at is not null)
                     order by lv.number desc limit 1) lv on true
      left join lateral (select * from revisions r where r.item_id = i.id
                          order by r.level = 'production' desc, r.at desc limit 1) rv on true
      left join lateral (select * from revisions r
                          where r.item_id = i.id and r.level = 'production'
                          order by r.at desc limit 1) mr on true
      join versions v on v.id = coalesce(mr.version_id, lv.id)";

/// The rows `item_current` and the tables disagree on (none), after `what`.
async fn current_holds(w: &World, what: &str) {
    let kept = "select item_id, latest_id, latest_at, rev_level, rev_label, rev_version,
                       rev_release, rev_at, rev_obsolete, main_label, main_version,
                       main_release, main_at, main_obsolete, in_review, shown_id, title,
                       part_number, properties
                  from item_current";
    let wrong: i64 = sqlx::query_scalar(&format!(
        "with worked as ({AS_WORKED_OUT}), kept as ({kept})
         select count(*) from ((select * from worked except select * from kept)
                               union all
                               (select * from kept except select * from worked)) wrong"
    ))
    .fetch_one(&w.api.pool)
    .await
    .unwrap();
    assert_eq!(
        wrong, 0,
        "item_current is not what the tables say after {what}"
    );
    let (items, kept): (i64, i64) =
        sqlx::query_as("select (select count(*) from items), (select count(*) from item_current)")
            .fetch_one(&w.api.pool)
            .await
            .unwrap();
    assert_eq!(items, kept, "an item without its row after {what}");
}

#[tokio::test]
async fn each_items_kept_row_follows_every_write_that_changes_it() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    let p = product(&w).await;
    current_holds(&w, "adding items").await;

    // a commit: the latest version, the title it shows
    let shaft_branch = first_branch(&p.shaft).id;
    api.m::<m::TakeLock>(
        &w.bea,
        OnBranch {
            branch: shaft_branch,
        },
    )
    .await;
    let mut sm = manifest("Shaft, longer");
    sm.part_number = Some("SH-2".into());
    let shaft2 = api
        .m::<m::CommitVersion>(
            &w.bea,
            next(shaft_branch, p.shaft.summary.latest, sm, 2, false),
        )
        .await;
    current_holds(&w, "a commit").await;

    // a branch, committed to, then deleted: its version no longer the latest
    let lighter = api
        .m::<m::StartBranch>(
            &w.cal,
            NewBranch {
                item: p.housing.summary.id,
                id: BranchId::new(),
                name: "Lighter".into(),
                from: p.housing.summary.latest,
            },
        )
        .await;
    api.m::<m::CommitVersion>(
        &w.cal,
        next(
            lighter.id,
            lighter.head,
            manifest("Housing, lighter"),
            3,
            false,
        ),
    )
    .await;
    current_holds(&w, "a commit on a branch").await;
    api.m::<m::DeleteBranch>(&w.cal, OnBranch { branch: lighter.id })
        .await;
    current_holds(&w, "deleting a branch").await;

    // in review, rejected: draft again
    approval_needed(&w, 1).await;
    let shaft_at = At {
        item: p.shaft.summary.id,
        version: shaft2.id,
    };
    let r = release(&w, &w.bea, Level::Production, &[shaft_at]).await;
    assert_eq!(r.state, ReleaseState::InReview);
    current_holds(&w, "submitting a release").await;
    api.m::<m::RejectRelease>(
        &rae,
        Reject {
            release: r.id,
            comment: "Not yet".into(),
        },
    )
    .await;
    current_holds(&w, "rejecting it").await;

    // approved: a revision, main
    let r = release(&w, &w.bea, Level::Production, &[shaft_at]).await;
    let done = api
        .m::<m::ApproveRelease>(&rae, OnRelease { release: r.id })
        .await;
    assert_eq!(done.state, ReleaseState::Released);
    current_holds(&w, "approving a release").await;

    // obsolete (asking, as approval is asked, an approver)
    api.m::<m::MakeObsolete>(
        &rae,
        Obsolete {
            item: p.shaft.summary.id,
            level: Level::Production,
            revision: "A".into(),
            reason: "Wrong bearing seat".into(),
        },
    )
    .await;
    current_holds(&w, "making a revision obsolete").await;
    let listed = api
        .m::<m::ListItems>(
            &w.dee,
            m::ItemQuery {
                project: w.project,
                q: Some("longer".into()),
                kind: None,
                offset: 0,
            },
        )
        .await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].part_number.as_deref(), Some("SH-2"));
    assert!(listed[0].main.as_ref().is_some_and(|m| m.obsolete));
}

// -- configurations ------------------------------------------------

fn configured(title: &str, names: &[&str]) -> Manifest {
    let mut m = manifest(title);
    m.configurations = names
        .iter()
        .enumerate()
        .map(|(i, n)| ItemConfiguration {
            id: i as u64 + 1,
            name: (*n).to_owned(),
            default: i == 0,
            part_number: Some(format!("AB-{}", n.replace(' ', ""))),
            description: None,
            properties: Default::default(),
            display_only: false,
        })
        .collect();
    m
}

async fn geometry_of(w: &World, s: &Session, r: &Release) -> Vec<Output> {
    w.api
        .m::<m::ListOutputs>(
            s,
            OutputQuery {
                release: Some(r.id),
                here: false,
            },
        )
        .await
        .into_iter()
        .filter(|o| o.kind == OutputKind::Geometry)
        .collect()
}

/// An output made: claimed, uploaded, done with a file.
async fn made(w: &World, s: &Session, o: &Output, n: u8) -> Output {
    let set = |state: OutputState, file: Option<OutputFile>| SetOutput {
        output: o.id,
        state,
        error: None,
        file,
        refuses: false,
    };
    w.api
        .m::<m::SetOutput>(s, set(OutputState::Making, None))
        .await;
    w.api
        .m::<m::SetOutput>(s, set(OutputState::Uploading, None))
        .await;
    w.api
        .m::<m::SetOutput>(
            s,
            set(
                OutputState::Done,
                Some(OutputFile {
                    name: format!("baked-{n}.vola"),
                    file: file(n),
                }),
            ),
        )
        .await
}

/// A release holding a part with configurations bakes each one's geometry
/// first: it is baking, nothing released, until every one is done; then it
/// is made, with a STEP, a thumbnail and a picture of each configuration.
#[tokio::test]
async fn a_release_is_made_once_every_configuration_is_baked() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let bracket = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        configured("Angle Bracket", &["40 mm", "60 mm", "80 mm"]),
        false,
    )
    .await;
    let plain = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        manifest("Pin"),
        false,
    )
    .await;
    let r = release(&w, &w.bea, Level::Prototype, &[at(&bracket), at(&plain)]).await;
    assert_eq!(r.state, ReleaseState::Baking);
    assert_eq!(r.decided_at, None);
    // nothing is released yet, and its items are in no other release
    let revs = api
        .m::<m::ListRevisions>(
            &w.bea,
            OnItem {
                item: bracket.summary.id,
            },
        )
        .await;
    assert!(revs.is_empty(), "{revs:?}");
    let e = api
        .m_err::<m::SubmitRelease>(
            &w.bea,
            submit_of(
                &w,
                Level::Prototype,
                vec![Line {
                    item: bracket.summary.id,
                    version: bracket.summary.latest,
                    revision: None,
                    raise: None,
                    message: None,
                }],
            ),
        )
        .await;
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");

    // a geometry to bake for each configuration of the part that has them,
    // and nothing else to make yet
    let all = api
        .m::<m::ListOutputs>(
            &w.bea,
            OutputQuery {
                release: Some(r.id),
                here: false,
            },
        )
        .await;
    assert_eq!(all.len(), 3, "{all:?}");
    let geometry = geometry_of(&w, &w.bea, &r).await;
    assert_eq!(
        geometry
            .iter()
            .map(|o| o.configuration.as_ref().unwrap().name.clone())
            .collect::<std::collections::BTreeSet<_>>(),
        ["40 mm", "60 mm", "80 mm"].map(str::to_owned).into()
    );
    assert!(geometry.iter().all(|o| o.item == bracket.summary.id));
    // they are this computer's to make
    let here = api
        .m::<m::ListOutputs>(
            &w.bea,
            OutputQuery {
                release: None,
                here: true,
            },
        )
        .await;
    assert_eq!(here.len(), 3);

    for (n, o) in geometry.iter().take(2).enumerate() {
        made(&w, &w.bea, o, n as u8 + 1).await;
    }
    let still = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(still.state, ReleaseState::Baking);
    made(&w, &w.bea, &geometry[2], 3).await;

    // the last one baked: the release is made
    let done = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(done.state, ReleaseState::Released);
    assert!(done.decided_at.is_some());
    let revs = api
        .m::<m::ListRevisions>(
            &w.bea,
            OnItem {
                item: bracket.summary.id,
            },
        )
        .await;
    assert_eq!(revs.len(), 1);
    // its outputs follow: of each configuration for the bracket, one each
    // for the pin
    let all = api
        .m::<m::ListOutputs>(
            &w.bea,
            OutputQuery {
                release: Some(r.id),
                here: false,
            },
        )
        .await;
    let of = |item: &Item, kind: OutputKind| {
        all.iter()
            .filter(|o| o.item == item.summary.id && o.kind == kind)
            .count()
    };
    assert_eq!(of(&bracket, OutputKind::Geometry), 3);
    assert_eq!(of(&bracket, OutputKind::Step), 3);
    assert_eq!(of(&bracket, OutputKind::Thumbnail), 3);
    assert_eq!(of(&bracket, OutputKind::Picture), 3);
    assert_eq!(of(&plain, OutputKind::Step), 1);
    assert_eq!(of(&plain, OutputKind::Geometry), 0);
    assert!(
        all.iter()
            .filter(|o| o.item == plain.summary.id)
            .all(|o| o.configuration.is_none())
    );
    current_holds(&w, "a release baked and made").await;
}

/// One configuration that does not build refuses the release: no revision
/// is made, what it held is Draft again and can be released anew.
#[tokio::test]
async fn a_configuration_that_does_not_build_refuses_the_release() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    approval_needed(&w, 1).await;
    let bracket = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        configured("Angle Bracket", &["60 mm", "60 mm stainless"]),
        false,
    )
    .await;
    let r = release(&w, &w.bea, Level::Production, &[at(&bracket)]).await;
    assert_eq!(r.state, ReleaseState::InReview);
    // nothing to bake until it is approved
    assert!(geometry_of(&w, &w.bea, &r).await.is_empty());
    let rae = user(api, &w.admin, "Rae", Some((w.project, Role::Approver))).await;
    let r = api
        .m::<m::ApproveRelease>(&rae, OnRelease { release: r.id })
        .await;
    assert_eq!(r.state, ReleaseState::Baking, "approved, not released");
    let geometry = geometry_of(&w, &w.bea, &r).await;
    assert_eq!(geometry.len(), 2);
    made(&w, &w.bea, &geometry[0], 1).await;

    // a failure that is not the configuration's is tried again
    let fail = |refuses: bool, error: &str| SetOutput {
        output: geometry[1].id,
        state: OutputState::Failed,
        error: Some(error.into()),
        file: None,
        refuses,
    };
    api.m::<m::SetOutput>(&w.bea, fail(false, "The file was not there"))
        .await;
    let still = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(still.state, ReleaseState::Baking);
    api.m::<m::SetOutput>(
        &w.bea,
        SetOutput {
            output: geometry[1].id,
            state: OutputState::Pending,
            error: None,
            file: None,
            refuses: false,
        },
    )
    .await;

    // it does not build: no release
    let o = api
        .m::<m::SetOutput>(
            &w.bea,
            fail(true, "Chamfer1: a 3 mm chamfer is wider than the edge"),
        )
        .await;
    assert_eq!(o.state, OutputState::Failed);
    let not = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(not.state, ReleaseState::NotReleased);
    assert_eq!(
        not.not_released.as_deref(),
        Some("60 mm stainless doesn't build: Chamfer1: a 3 mm chamfer is wider than the edge")
    );
    let revs = api
        .m::<m::ListRevisions>(
            &w.bea,
            OnItem {
                item: bracket.summary.id,
            },
        )
        .await;
    assert!(revs.is_empty(), "no revision was made: {revs:?}");
    // nothing of it is left to make
    let here = api
        .m::<m::ListOutputs>(
            &w.bea,
            OutputQuery {
                release: None,
                here: true,
            },
        )
        .await;
    assert!(here.is_empty(), "{here:?}");
    let e = api
        .m_err::<m::SetOutput>(
            &w.bea,
            SetOutput {
                output: geometry[1].id,
                state: OutputState::Pending,
                error: None,
                file: None,
                refuses: false,
            },
        )
        .await;
    assert_eq!(e.code, ErrorCode::Conflict);
    current_holds(&w, "a release not made").await;
    // Draft again: released anew
    let again = release(&w, &w.bea, Level::Production, &[at(&bracket)]).await;
    assert_eq!(again.state, ReleaseState::InReview);
}

/// A version whose model has required properties not set
/// plans with a blocking problem naming them and is refused at submit,
/// whoever asks; the next version, with them set, is released.
#[tokio::test]
async fn a_version_with_required_properties_not_set_is_not_released() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let mut m = manifest("Standoff");
    m.unset = vec![UnsetProperty {
        key: "part_number".into(),
        name: "Part number".into(),
        configurations: vec!["Short".into()],
        of: 2,
    }];
    let item = add_item(api, &w.bea, w.project, ItemKind::Part, m, true).await;
    let picked = [at(&item)];
    let p = plan(&w, &w.bea, Level::Production, &picked).await;
    let problems = &p.lines[0].problems;
    assert!(
        problems.iter().any(
            |x| matches!(x, Problem::RequiredUnset { unset } if unset[0].name == "Part number")
        ),
        "{problems:?}"
    );
    assert!(problems.iter().any(Problem::blocks));
    let e = api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&p)))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    assert!(
        e.message.contains("1 required value is not set"),
        "{}",
        e.message
    );
    // set, committed: released
    let first = first_branch(&item).id;
    let v2 = api
        .m::<m::CommitVersion>(
            &w.bea,
            next(first, item.summary.latest, manifest("Standoff"), 2, false),
        )
        .await;
    let picked = [At {
        item: item.summary.id,
        version: v2.id,
    }];
    let p = plan(&w, &w.bea, Level::Production, &picked).await;
    assert!(p.lines[0].problems.iter().all(|x| !x.blocks()));
    let r = release(&w, &w.bea, Level::Production, &picked).await;
    assert_eq!(r.lines.len(), 1);
}

/// An algorithmic part's manifest: its script hashed, the
/// argument it declares, and why it cannot be released, where it cannot.
fn scripted(title: &str, refused: Option<&str>) -> Manifest {
    let mut m = manifest(title);
    m.algo = Some(AlgoManifest {
        script: "0123456789abcdef".into(),
        api: 1,
        arguments: vec![serde_json::json!({"name": "length", "kind": "length", "default": 80.0})],
        refused: refused.map(str::to_owned),
    });
    m
}

/// One set of the plate's arguments an assembly uses `count` times.
fn plate_set(length: f64, count: u32) -> UsedSet {
    UsedSet {
        key: format!("plate-{length}"),
        values: BTreeMap::from([("length".to_owned(), serde_json::json!(length))]),
        in_default: None,
        part_number: Some(format!("PL-{length}")),
        label: if length == 80.0 {
            String::new()
        } else {
            format!("{length} mm")
        },
        count,
    }
}

/// A fixture using the plate at 80 mm twice and at 120 mm once.
async fn fixture_of(w: &World, plate: &Item) -> Item {
    let mut am = manifest("Fixture");
    am.references.push(Reference {
        sets: vec![plate_set(80.0, 2), plate_set(120.0, 1)],
        item: plate.summary.id,
        version: plate.summary.latest,
        follows: None,
        kind: RefKind::Component,
        count: 3,
        in_default: None,
        configurations: vec![],
    });
    add_item(&w.api, &w.bea, w.project, ItemKind::Assembly, am, false).await
}

/// A release of an algorithmic part locks its script and bakes nothing: it
/// is made at once (hardened in .17).
#[tokio::test]
async fn an_algorithmic_parts_release_bakes_nothing() {
    let Some(w) = world().await else { return };
    let plate = add_item(
        &w.api,
        &w.bea,
        w.project,
        ItemKind::Part,
        scripted("Plate", None),
        false,
    )
    .await;
    let r = release(&w, &w.bea, Level::Prototype, &[at(&plate)]).await;
    assert_eq!(r.state, ReleaseState::Released);
    assert!(geometry_of(&w, &w.bea, &r).await.is_empty());
    current_holds(&w, "a script released").await;
}

/// An assembly using sets of an algorithmic part's arguments is baking
/// until each set it uses is baked, one geometry each however many times it
/// is used, of the part's version; then it is made.
#[tokio::test]
async fn an_assembly_is_released_once_each_set_it_uses_is_baked() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let plate = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        scripted("Plate", None),
        false,
    )
    .await;
    let fixture = fixture_of(&w, &plate).await;
    let r = release(&w, &w.bea, Level::Prototype, &[at(&plate), at(&fixture)]).await;
    assert_eq!(r.state, ReleaseState::Baking);
    let geometry = geometry_of(&w, &w.bea, &r).await;
    let keys: std::collections::BTreeSet<String> = geometry
        .iter()
        .map(|o| o.set.as_ref().expect("a set's").key.clone())
        .collect();
    assert_eq!(keys, ["plate-120", "plate-80"].map(str::to_owned).into());
    assert!(
        geometry
            .iter()
            .all(|o| o.item == plate.summary.id && o.version == plate.summary.latest),
        "of the part's version: {geometry:?}"
    );
    assert!(geometry.iter().all(|o| o.configuration.is_none()));
    made(&w, &w.bea, &geometry[0], 1).await;
    let still = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(still.state, ReleaseState::Baking);
    made(&w, &w.bea, &geometry[1], 2).await;
    let done = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(done.state, ReleaseState::Released);
    current_holds(&w, "an assembly's sets baked and released").await;
}

/// A set the script refuses does not release the assembly, the set named by
/// its part number with the script's line and sentence.
#[tokio::test]
async fn a_set_that_does_not_build_does_not_release_the_assembly() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let plate = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Part,
        scripted("Plate", None),
        false,
    )
    .await;
    let fixture = fixture_of(&w, &plate).await;
    let r = release(&w, &w.bea, Level::Prototype, &[at(&plate), at(&fixture)]).await;
    let geometry = geometry_of(&w, &w.bea, &r).await;
    let longer = geometry
        .iter()
        .find(|o| o.set.as_ref().is_some_and(|s| s.key == "plate-120"))
        .expect("the 120 mm set");
    api.m::<m::SetOutput>(
        &w.bea,
        SetOutput {
            output: longer.id,
            state: OutputState::Failed,
            error: Some("Line 9: Make the plate shorter".into()),
            file: None,
            refuses: true,
        },
    )
    .await;
    let not = api
        .m::<m::GetRelease>(&w.bea, OnRelease { release: r.id })
        .await;
    assert_eq!(not.state, ReleaseState::NotReleased);
    assert_eq!(
        not.not_released.as_deref(),
        Some("PL-120 doesn't build: Line 9: Make the plate shorter")
    );
    current_holds(&w, "a set not baked").await;
}

/// A script that does not build at its defaults, or whose part number
/// leaves out an argument, plans with a blocking problem and is refused at
/// submit, whoever asks.
#[tokio::test]
async fn a_script_that_does_not_build_is_not_released() {
    let Some(w) = world().await else { return };
    let why = "Line 3: the part number does not use Length";
    let plate = add_item(
        &w.api,
        &w.bea,
        w.project,
        ItemKind::Part,
        scripted("Plate", Some(why)),
        false,
    )
    .await;
    let picked = [at(&plate)];
    let p = plan(&w, &w.bea, Level::Production, &picked).await;
    let problems = &p.lines[0].problems;
    assert!(
        problems
            .iter()
            .any(|x| matches!(x, Problem::ScriptRefused { why: w } if w == why)),
        "{problems:?}"
    );
    assert!(problems.iter().any(Problem::blocks));
    let e = w
        .api
        .m_err::<m::SubmitRelease>(&w.bea, submit_of(&w, Level::Production, lines_of(&p)))
        .await;
    assert_eq!(e.code, ErrorCode::Invalid);
    assert_eq!(e.message, format!("Plate cannot be released yet. {why}"));
}
