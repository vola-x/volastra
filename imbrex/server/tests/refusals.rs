//! What Imbrex refuses itself, whatever the app checked before it sent, each refusal held to its words: a version using files
//! that are only on the committer's computer, a reference of a kind that does
//! not fit, one into a project the committer is not in, and one making an item
//! use itself at any depth, or two parts use each other's interface. Then what Imbrex refuses by a document's uid, a
//! copy of an item's file, two Adds of one document at once too, and who holds a part number, told to someone outside
//! its project by the number alone.

mod common;

use axum::http::Method as Verb;
use cad_brand::PDM;
use common::*;
use pdm_protocol::methods::{self as m, HeldNumbers, LIST_PAGE, OnItem, Uids};
use pdm_protocol::*;

/// A reference to `item` as it is now.
fn uses(item: &Item, kind: RefKind) -> Reference {
    Reference {
        sets: vec![],
        item: item.summary.id,
        version: item.summary.latest,
        follows: None,
        kind,
        count: 1,
        in_default: None,
        configurations: vec![],
    }
}

fn outside(label: &str, kind: RefKind, missing: bool) -> OutsideFile {
    OutsideFile {
        label: label.into(),
        kind,
        missing,
    }
}

/// A new part whose document is `uid`.
fn with_uid(project: ProjectId, title: &str, uid: &str) -> NewItem {
    let mut n = new_item(project, ItemKind::Part, manifest(title), false);
    n.uid = Some(uid.into());
    n
}

/// An Add's refusal of a copy of `title`'s document, to someone who may see it.
fn copy_of(title: &str) -> String {
    format!(
        "This file is a copy of {title}, which is in {PDM}. Open {title} from {PDM}, or use Save As to make it a new part."
    )
}

#[tokio::test]
async fn a_version_using_files_only_on_the_committers_computer_is_refused_by_their_names() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let s = &w.bea;
    let only_here = |names: &str| {
        format!(
            "Add {names} to {PDM} first. Otherwise other people cannot open this, because those files are only on your computer."
        )
    };
    // what the files are, as an assembly's components: what is said
    let cases = [
        (vec![("Bracket", false)], only_here("Bracket")),
        (
            vec![("Bracket", false), ("Pin", false), ("Plate", false)],
            only_here("Bracket and 2 more"),
        ),
        // one not found on the computer is said first, the others after
        (
            vec![("Bracket", false), ("Pin", true)],
            format!("Pin was not found on your computer. Find it and add it to {PDM} first."),
        ),
        (
            vec![("Pin", true), ("Plate", true)],
            format!(
                "Pin and 1 more were not found on your computer. Find them and add them to {PDM} first."
            ),
        ),
    ];
    // an Add
    for (files, said) in &cases {
        let mut man = manifest("Hinge");
        man.outside = files
            .iter()
            .map(|(l, missing)| outside(l, RefKind::Component, *missing))
            .collect();
        let e = api
            .m_err::<m::AddItem>(s, new_item(w.project, ItemKind::Assembly, man, false))
            .await;
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Invalid, said.as_str())
        );
    }
    // a commit, of a drawing's models alike, the lock its committer's
    let drawing = add_item(
        api,
        s,
        w.project,
        ItemKind::Drawing,
        manifest("Hinge drawing"),
        true,
    )
    .await;
    let branch = first_branch(&drawing).id;
    for (files, said) in &cases {
        let mut man = manifest("Hinge drawing");
        man.outside = files
            .iter()
            .map(|(l, missing)| outside(l, RefKind::Model, *missing))
            .collect();
        let e = api
            .m_err::<m::CommitVersion>(s, next(branch, drawing.summary.latest, man, 2, true))
            .await;
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Invalid, said.as_str())
        );
    }
    // no version was written, and the next without them goes
    let on = OnItem {
        item: drawing.summary.id,
    };
    let now = api.m::<m::GetItem>(s, on).await;
    assert_eq!(now.summary.latest, drawing.summary.latest);
    let v = api
        .m::<m::CommitVersion>(
            s,
            next(
                branch,
                drawing.summary.latest,
                manifest("Hinge drawing"),
                2,
                false,
            ),
        )
        .await;
    assert_eq!(v.number, 2);
}

#[tokio::test]
async fn a_reference_that_does_not_fit_is_refused_saying_why() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let s = &w.bea;
    let pin = add_item(api, s, w.project, ItemKind::Part, manifest("Pin"), false).await;
    let plate = add_item(api, s, w.project, ItemKind::Part, manifest("Plate"), false).await;
    let mut dm = manifest("Pin drawing");
    dm.references.push(uses(&pin, RefKind::Model));
    let drawing = add_item(api, s, w.project, ItemKind::Drawing, dm, false).await;

    let pin_as = |change: &dyn Fn(&mut Reference)| {
        let mut r = uses(&pin, RefKind::Component);
        change(&mut r);
        vec![r]
    };
    let drawn = "Pin drawing is a drawing, and other items cannot use a drawing";
    let cases: Vec<(ItemKind, Vec<Reference>, &str)> = vec![
        // a component is an assembly's alone, a model a drawing's alone
        (
            ItemKind::Part,
            vec![uses(&pin, RefKind::Component)],
            "Only an assembly can have components, so this part cannot use Pin",
        ),
        (
            ItemKind::Drawing,
            vec![uses(&pin, RefKind::Component)],
            "Only an assembly can have components, so this drawing cannot use Pin",
        ),
        (
            ItemKind::Assembly,
            vec![uses(&pin, RefKind::Model)],
            "Only a drawing can show models, so this assembly cannot show Pin",
        ),
        (
            ItemKind::Part,
            vec![uses(&pin, RefKind::Model)],
            "Only a drawing can show models, so this part cannot show Pin",
        ),
        // nothing uses a drawing
        (
            ItemKind::Assembly,
            vec![uses(&drawing, RefKind::Component)],
            drawn,
        ),
        (
            ItemKind::Drawing,
            vec![uses(&drawing, RefKind::Model)],
            drawn,
        ),
        // how many, once each
        (
            ItemKind::Assembly,
            pin_as(&|r| r.count = 0),
            "The number of times an item is used must be at least 1",
        ),
        (
            ItemKind::Assembly,
            vec![
                uses(&pin, RefKind::Component),
                uses(&pin, RefKind::Component),
            ],
            "Each item can only be listed once for each type of reference",
        ),
        // a version that is the item's, committed
        (
            ItemKind::Assembly,
            pin_as(&|r| r.version = VersionId::new()),
            "This uses a version of an item that has not been committed",
        ),
        (
            ItemKind::Assembly,
            pin_as(&|r| r.version = plate.summary.latest),
            "This uses a version of an item that has not been committed",
        ),
        // what it follows, there to follow
        (
            ItemKind::Assembly,
            pin_as(&|r| r.follows = Some(Follow::Branch(first_branch(&plate).id))),
            "This follows a branch that belongs to another item",
        ),
        (
            ItemKind::Assembly,
            pin_as(&|r| r.follows = Some(Follow::Main)),
            "This follows main of an item that does not have a Production release",
        ),
    ];
    for (kind, references, said) in cases {
        let mut man = manifest("Hinge");
        man.references = references;
        let e = api
            .m_err::<m::AddItem>(s, new_item(w.project, kind, man, false))
            .await;
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Invalid, said),
            "{kind:?}"
        );
    }
    // what fits goes: an assembly of a part, a drawing of the assembly
    let mut man = manifest("Hinge");
    man.references.push(pin_as(&|r| r.count = 4).remove(0));
    let hinge = add_item(api, s, w.project, ItemKind::Assembly, man, false).await;
    let mut man = manifest("Hinge drawing");
    man.references.push(uses(&hinge, RefKind::Model));
    add_item(api, s, w.project, ItemKind::Drawing, man, false).await;
}

#[tokio::test]
async fn a_version_never_uses_an_item_in_a_project_its_committer_is_not_in() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let gears = api
        .m::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Gears".into(),
            },
        )
        .await;
    let cam = add_item(
        api,
        &w.admin,
        gears.id,
        ItemKind::Part,
        manifest("Cam"),
        false,
    )
    .await;
    let said = "Cam is in a project you are not in. Ask an admin to add you to it.";
    let using = |kind: ItemKind, rk: RefKind| {
        let mut man = manifest("Hinge");
        man.references.push(uses(&cam, rk));
        new_item(w.project, kind, man, false)
    };
    for (kind, rk) in [
        (ItemKind::Assembly, RefKind::Component),
        (ItemKind::Drawing, RefKind::Model),
    ] {
        let e = api.m_err::<m::AddItem>(&w.bea, using(kind, rk)).await;
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Forbidden, said),
            "{kind:?}"
        );
    }
    // a commit alike
    let hinge = add_item(
        api,
        &w.bea,
        w.project,
        ItemKind::Assembly,
        manifest("Hinge"),
        true,
    )
    .await;
    let mut man = manifest("Hinge");
    man.references.push(uses(&cam, RefKind::Component));
    let commit = next(first_branch(&hinge).id, hinge.summary.latest, man, 2, false);
    let e = api.m_err::<m::CommitVersion>(&w.bea, commit.clone()).await;
    assert_eq!((e.code, e.message.as_str()), (ErrorCode::Forbidden, said));
    // once she is in it, as a viewer even, everyone it is shared with can
    // open it: it goes
    api.m::<m::SetRole>(
        &w.admin,
        SetRole {
            project: gears.id,
            user: w.bea.me.user.id,
            role: Role::Viewer,
        },
    )
    .await;
    api.m::<m::CommitVersion>(&w.bea, commit).await;
    // an admin is in every project
    api.m::<m::AddItem>(&w.admin, using(ItemKind::Assembly, RefKind::Component))
        .await;
}

#[tokio::test]
async fn an_item_never_uses_itself_at_any_depth() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let s = &w.bea;
    let pin = add_item(api, s, w.project, ItemKind::Part, manifest("Pin"), false).await;
    let assembly = |title: &str, of: &Item, keep_lock: bool| {
        let mut man = manifest(title);
        man.references.push(uses(of, RefKind::Component));
        add_item(api, s, w.project, ItemKind::Assembly, man, keep_lock)
    };
    // Cart uses Frame, which uses Hinge, which uses Pin
    let hinge = assembly("Hinge", &pin, true).await;
    let frame = assembly("Frame", &hinge, false).await;
    let cart = assembly("Cart", &frame, false).await;
    let branch = first_branch(&hinge).id;
    let hinge_using = |items: &[&Item]| {
        let mut man = manifest("Hinge");
        man.references = items.iter().map(|i| uses(i, RefKind::Component)).collect();
        next(branch, hinge.summary.latest, man, 2, true)
    };
    let cases: [(Vec<&Item>, String); 3] = [
        (vec![&hinge], "An item cannot use itself".into()),
        (
            vec![&pin, &frame],
            "Frame already uses this assembly, so this assembly cannot use Frame".into(),
        ),
        (
            vec![&cart, &pin],
            "Cart already uses this assembly, so this assembly cannot use Cart".into(),
        ),
    ];
    for (items, said) in cases {
        let e = api.m_err::<m::CommitVersion>(s, hinge_using(&items)).await;
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Invalid, said.as_str())
        );
    }
    // no version was written; one using what does not use it goes
    let on = OnItem {
        item: hinge.summary.id,
    };
    assert_eq!(
        api.m::<m::GetItem>(s, on).await.summary.latest,
        hinge.summary.latest
    );
    let plate = add_item(api, s, w.project, ItemKind::Part, manifest("Plate"), false).await;
    api.m::<m::CommitVersion>(s, hinge_using(&[&pin, &plate]))
        .await;
}

/// The one plane every part of these tests offers.
fn seat() -> InterfaceItem {
    InterfaceItem {
        id: 7,
        label: "Seat".into(),
        key: "seat".into(),
    }
}

/// A part that offers its seat and has a copy of the seat of each of `of`, an
/// item at a version.
fn seated(title: &str, of: &[(ItemId, VersionId)]) -> Manifest {
    let mut m = manifest(title);
    m.offers = vec![InterfaceOffer {
        configuration: 1,
        default: true,
        items: vec![seat()],
    }];
    m.interface_uses = of
        .iter()
        .map(|(item, version)| InterfaceUse {
            item: *item,
            version: *version,
            configuration: None,
            of: seat(),
        })
        .collect();
    m
}

fn at(item: &Item) -> (ItemId, VersionId) {
    (item.summary.id, item.summary.latest)
}

fn both_ways(title: &str) -> String {
    format!(
        "{title} already uses this part's interface, so this part cannot use the interface of {title}. Use Break Link in one of them."
    )
}

#[tokio::test]
async fn two_parts_never_use_each_others_interface() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let add = |s, m| add_item(api, s, w.project, ItemKind::Part, m, true);
    // Mast uses Deck's, which uses Hull's
    let hull = add(&w.bea, seated("Hull", &[])).await;
    let deck = add(&w.cal, seated("Deck", &[at(&hull)])).await;
    let mast = add(&w.cal, seated("Mast", &[at(&deck)])).await;
    let hull_using = |of: &[(ItemId, VersionId)]| {
        let man = seated("Hull", of);
        next(first_branch(&hull).id, hull.summary.latest, man, 2, true)
    };
    for (of, said) in [(&deck, "Deck"), (&mast, "Mast")] {
        let e = api
            .m_err::<m::CommitVersion>(&w.bea, hull_using(&[at(of)]))
            .await;
        assert_eq!((e.code, e.message), (ErrorCode::Invalid, both_ways(said)));
    }
    // what they use themselves is no loop
    let keel = add(&w.cal, seated("Keel", &[])).await;
    let hull_2 = api
        .m::<m::CommitVersion>(&w.bea, hull_using(&[at(&keel)]))
        .await;

    // two people, each with half: Keel takes Hull's first version, from before
    // Hull used Keel's
    let keel_using = |parent: VersionId, of: &[(ItemId, VersionId)], n: u8| {
        next(first_branch(&keel).id, parent, seated("Keel", of), n, true)
    };
    let e = api
        .m_err::<m::CommitVersion>(&w.cal, keel_using(keel.summary.latest, &[at(&hull)], 2))
        .await;
    assert_eq!((e.code, e.message), (ErrorCode::Invalid, both_ways("Hull")));
    // the link broken in Hull, Keel may
    let man = seated("Hull", &[]);
    let commit = next(first_branch(&hull).id, hull_2.id, man, 3, true);
    api.m::<m::CommitVersion>(&w.bea, commit).await;
    api.m::<m::CommitVersion>(&w.cal, keel_using(keel.summary.latest, &[at(&hull)], 2))
        .await;
}

/// Both halves of a loop committed at the same moment: one goes, whichever is
/// first, and the other is told of it.
#[tokio::test]
async fn of_two_commits_at_once_that_make_a_loop_one_is_refused() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    for n in 0..6 {
        let add = |s, title: &str| {
            let m = seated(title, &[]);
            add_item(api, s, w.project, ItemKind::Part, m, true)
        };
        let bow = add(&w.bea, "Bow").await;
        let stern = add(&w.cal, "Stern").await;
        let send = |s: &Session, one: &Item, title: &str, other: &Item| {
            let man = seated(title, &[at(other)]);
            let commit = next(first_branch(one).id, one.summary.latest, man, 2, false);
            let token = s.token.clone();
            async move {
                let path = format!("/v1/call/{}", m::CommitVersion::NAME);
                let body = serde_json::to_value(commit).unwrap();
                api.request(Verb::POST, &path, Some(&token), Some(body))
                    .await
            }
        };
        let (a, b) = tokio::join!(
            send(&w.bea, &bow, "Bow", &stern),
            send(&w.cal, &stern, "Stern", &bow)
        );
        let (went, not) = match a.0.is_success() {
            true => (a, b),
            false => (b, a),
        };
        assert!(
            went.0.is_success(),
            "round {n}: neither went: {went:?} {not:?}"
        );
        assert!(!not.0.is_success(), "round {n}: both went");
        let said = not.1["message"].as_str().unwrap_or_default().to_owned();
        assert!(
            [both_ways("Bow"), both_ways("Stern")].contains(&said),
            "round {n}: {said}"
        );
    }
}

#[tokio::test]
async fn a_copy_of_an_items_document_is_refused_by_its_uid_two_adds_at_once_too() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let gears = api
        .m::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Gears".into(),
            },
        )
        .await;
    let eve = user(api, &w.admin, "Eve", Some((gears.id, Role::Editor))).await;
    let pin = api
        .m::<m::AddItem>(&w.bea, with_uid(w.project, "Pin", "doc-pin"))
        .await;
    // a copy of its file, by someone who may see the item: named
    let e = api
        .m_err::<m::AddItem>(&w.cal, with_uid(w.project, "Pin copy", "doc-pin"))
        .await;
    assert_eq!(
        (e.code, e.message.as_str()),
        (ErrorCode::Conflict, copy_of("Pin").as_str())
    );
    // by someone outside its project, into their own: not named
    let e = api
        .m_err::<m::AddItem>(&eve, with_uid(gears.id, "Pin copy", "doc-pin"))
        .await;
    assert_eq!(
        (e.code, e.message),
        (
            ErrorCode::Conflict,
            format!(
                "This file is a copy of an item in {PDM}, in a project you are not in. Use Save As to make it a new part."
            )
        )
    );
    // found by its uid where it may be seen, with the version its file
    // became; nowhere else
    let ask = Uids {
        uids: vec!["doc-pin".into(), "doc-none".into()],
    };
    let found = api.m::<m::ItemsByUid>(&w.cal, ask.clone()).await;
    assert_eq!(
        found
            .iter()
            .map(|b| (b.uid.as_str(), b.item.id, b.version))
            .collect::<Vec<_>>(),
        [("doc-pin", pin.summary.id, pin.summary.latest)]
    );
    assert!(api.m::<m::ItemsByUid>(&eve, ask).await.is_empty());
    // a page of uids at most in one call: the app asks a page at a time
    let e = api
        .m_err::<m::ItemsByUid>(
            &w.cal,
            Uids {
                uids: (0..=LIST_PAGE).map(|i| format!("doc-{i}")).collect(),
            },
        )
        .await;
    assert_eq!(
        (e.code, e.message),
        (
            ErrorCode::Invalid,
            format!("You can ask for at most {LIST_PAGE} documents at a time")
        )
    );

    // two Adds of one document at once, by two people: one goes, the other
    // is refused as its copy, never failing on the uid's key. Several
    // documents, so the two run side by side at least once.
    let add = |s: &Session, title: &str, uid: &str| {
        let body = serde_json::to_value(with_uid(w.project, title, uid)).unwrap();
        let token = s.token.clone();
        async move {
            api.request(Verb::POST, "/v1/call/items.add", Some(&token), Some(body))
                .await
        }
    };
    for n in 0..6 {
        let uid = format!("doc-bolt-{n}");
        let (a, b) = tokio::join!(add(&w.bea, "Bolt", &uid), add(&w.cal, "Bolt", &uid));
        let mut statuses = [a.0.as_u16(), b.0.as_u16()];
        statuses.sort();
        assert_eq!(statuses, [200, 409], "{a:?} {b:?}");
        let refused = if a.0.is_success() { &b.1 } else { &a.1 };
        assert_eq!(refused["code"], "conflict", "{refused}");
        assert_eq!(refused["message"], copy_of("Bolt").as_str());
    }
}

#[tokio::test]
async fn who_holds_a_part_number_is_told_outside_its_project_by_the_number_alone() {
    let Some(w) = world().await else { return };
    let api = &w.api;
    let gears = api
        .m::<m::AddProject>(
            &w.admin,
            NewProject {
                name: "Gears".into(),
            },
        )
        .await;
    let eve = user(api, &w.admin, "Eve", Some((gears.id, Role::Editor))).await;
    let mut man = manifest("Pin");
    man.part_number = Some("PN-1".into());
    let pin = add_item(api, &w.bea, w.project, ItemKind::Part, man, false).await;
    // as typed: its case and spaces aside
    let ask = || HeldNumbers {
        numbers: vec![" pn-1".into()],
        item: None,
    };
    // in its project, and to an admin: which item holds it
    for s in [&w.cal, &w.admin] {
        let held = api.m::<m::NumbersHeld>(s, ask()).await;
        assert_eq!(
            held.iter()
                .map(|h| (h.number.as_str(), h.item, h.title.as_str()))
                .collect::<Vec<_>>(),
            [("PN-1", pin.summary.id, "Pin")]
        );
    }
    // outside it: the number alone
    let held = api.m::<m::NumbersHeld>(&eve, ask()).await;
    assert_eq!(
        held,
        [NumberHolder {
            number: "PN-1".into(),
            item: ItemId(uuid::Uuid::nil()),
            ..Default::default()
        }]
    );
    // an Add giving it is refused by the number alone too
    let mut man = manifest("Disc");
    man.part_number = Some("PN-1".into());
    let e = api
        .m_err::<m::AddItem>(&eve, new_item(gears.id, ItemKind::Part, man, false))
        .await;
    assert_eq!(
        (e.code, e.message),
        (
            ErrorCode::Invalid,
            format!("Part number 'PN-1' already exists within {PDM}. It must be unique.")
        )
    );
}
