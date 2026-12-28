//! Working on items against a live server (`common`): a new item and its
//! working copy, commit, following a branch and main, locking a version and
//! carrying on an unlocked branch, work kept when a branch is unlocked from
//! another computer, a commit whose answer was lost.

mod common;

use common::*;
use pdm_client::layout;
use pdm_client::{Client, Error, NewWork, Notice, Work, files, http};
use pdm_protocol::methods::{
    CommitVersion, PlanRelease as PlanMethod, ReleaseLock, SubmitRelease as SubmitMethod,
};
use pdm_protocol::*;
use std::fs;
use std::path::PathBuf;

impl World {
    /// A file as the app saved it.
    fn saved(&self, bytes: &[u8]) -> PathBuf {
        let p = self
            .dir
            .join(format!("saved-{}.vola", uuid::Uuid::now_v7()));
        fs::write(&p, bytes).unwrap();
        p
    }

    /// Ada releases `version` of `item` at `level`, as planned.
    async fn release(&self, item: ItemId, version: VersionId, level: Level) -> Release {
        let plan = http::call::<PlanMethod>(
            &self.server,
            &self.ada.token,
            &PlanRelease {
                project: self.project,
                level,
                items: vec![At { item, version }],
            },
        )
        .await
        .unwrap();
        http::call::<SubmitMethod>(
            &self.server,
            &self.ada.token,
            &SubmitRelease {
                id: ReleaseId::new(),
                project: self.project,
                level,
                lines: plan
                    .lines
                    .iter()
                    .map(|l| Line {
                        item: l.item,
                        version: l.version,
                        revision: None,
                        raise: None,
                        message: None,
                    })
                    .collect(),
                message: String::new(),
            },
        )
        .await
        .unwrap()
    }
}

fn work(title: &str, keep_lock: bool) -> Work {
    Work {
        manifest: Manifest {
            title: title.into(),
            part_number: Some(common::unique_number()),
            ..Default::default()
        },
        message: "A change".into(),
        keep_lock,
        ..Default::default()
    }
}

/// Ada's new part, `bytes` its first version, locked to her when `keep`.
async fn part(w: &World, c: &Client, bytes: &[u8], keep: bool) -> (Item, PathBuf) {
    c.add_item(NewWork {
        project: w.project,
        kind: ItemKind::Part,
        file: w.saved(bytes),
        branch_name: "first".into(),
        work: work("Bracket", keep),
        copied_from: None,
        uid: None,
        item: None,
    })
    .await
    .unwrap()
}

fn first(item: &Item) -> BranchId {
    item.branches[0].id
}

fn writable(p: &PathBuf) -> bool {
    !fs::metadata(p).unwrap().permissions().readonly()
}

#[tokio::test]
async fn a_new_item_is_committed_from_its_working_copy_onto_its_branch() {
    let Some(w) = world().await else { return };
    let c = w.client(&w.ada, "ada").await;
    let thumb = w.saved(b"a png");
    let (picture, features) = (w.saved(b"a large png"), w.saved(b"{\"format\":1}"));
    let (item, path) = c
        .add_item(NewWork {
            project: w.project,
            kind: ItemKind::Part,
            file: w.saved(b"version one"),
            branch_name: "first".into(),
            work: Work {
                thumbnail: Some(thumb),
                picture: Some(picture),
                features: Some(features),
                ..work("Bracket", true)
            },
            copied_from: None,
            uid: None,
            item: None,
        })
        .await
        .unwrap();
    let (id, b) = (item.summary.id, first(&item));
    let v1 = item.summary.latest;
    assert_eq!(path, c.cache().head_file(id, Follow::Branch(b)));
    assert_eq!(fs::read(&path).unwrap(), b"version one");
    assert!(writable(&path), "the working copy");
    let rec = w.store.record(id, v1).unwrap();
    assert_eq!((rec.branch, rec.parent), (b, None));
    // what the commit keeps beside the file, each in the manifest by its
    // hash: the thumbnail, the large picture, the part's features
    let kept = [
        (layout::THUMBNAIL, rec.manifest.thumbnail.clone()),
        (layout::PICTURE, rec.manifest.picture.clone()),
        (layout::FEATURES, rec.manifest.features.clone()),
    ];
    for (name, recorded) in kept {
        assert_eq!(
            Some(files::hash(&w.store.layout().version(id, v1).join(name)).unwrap()),
            recorded,
            "{name}"
        );
    }
    let f = rec.manifest.features.clone().unwrap();
    assert_eq!(
        c.read_beside(id, v1, layout::FEATURES, &f).await.unwrap(),
        b"{\"format\":1}"
    );
    assert!(c.cache().held(id, v1).is_some());

    assert!(matches!(
        c.commit(id, b, work("Bracket", true)).await,
        Err(Error::NothingToCommit(_))
    ));
    fs::write(&path, b"version two").unwrap();
    assert!(c.has_work(id, b).await.unwrap());
    let v2 = c.commit(id, b, work("Bracket", true)).await.unwrap();
    assert_eq!((v2.number, v2.parent, v2.branch), (2, Some(v1), b));
    assert_eq!(
        fs::read(w.store.layout().file(id, v2.id)).unwrap(),
        b"version two"
    );
    assert_eq!(w.store.record(id, v2.id).unwrap().parent, Some(v1));
    assert!(!c.has_work(id, b).await.unwrap());
    assert!(writable(&path), "still locked");

    fs::write(&path, b"version three").unwrap();
    let v3 = c.commit(id, b, work("Bracket", false)).await.unwrap();
    assert_eq!(v3.number, 3);
    assert!(!writable(&path), "unlocked: read-only");
    assert!(matches!(
        c.commit(id, b, work("Bracket", false)).await,
        Err(Error::NotEditing(_))
    ));
}

/// A version made from a file of the app's engine is `item.vola` in the
/// store and every cache: the working copy, a commit
/// of it, another computer's copy of the version and of the branch's
/// head, and a store copy put back.
#[tokio::test]
async fn a_version_keeps_its_engines_name_in_the_store_and_every_cache() {
    let Some(w) = world().await else { return };
    let a = w.client(&w.ada, "ada").await;
    let src = w.dir.join(format!("saved-{}.vola", uuid::Uuid::now_v7()));
    fs::write(&src, b"one").unwrap();
    let (item, path) = a
        .add_item(NewWork {
            project: w.project,
            kind: ItemKind::Part,
            file: src,
            branch_name: "first".into(),
            work: work("Bracket", true),
            copied_from: None,
            uid: None,
            item: None,
        })
        .await
        .unwrap();
    let (id, b, v1) = (item.summary.id, first(&item), item.summary.latest);
    let own = |p: &std::path::Path| p.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(own(&path), "item.vola", "the working copy");
    assert!(writable(&path));
    let stored = w.store.layout().file(id, v1);
    assert_eq!(
        (own(&stored), fs::read(&stored).unwrap()),
        ("item.vola".into(), b"one".to_vec())
    );
    fs::write(&path, b"two").unwrap();
    let v2 = a.commit(id, b, work("Bracket", true)).await.unwrap();
    let stored2 = w.store.layout().version(id, v2.id).join("item.vola");
    assert_eq!(fs::read(&stored2).unwrap(), b"two");
    assert_eq!(a.cache().head_file(id, Follow::Branch(b)), path);

    // another computer: the version and the branch's head, by that name
    let bea = w.person("Bea").await;
    let c = w.client(&bea, "bea").await;
    let opened = c.open(id, v1).await.unwrap();
    assert_eq!(
        (own(&opened), fs::read(&opened).unwrap()),
        ("item.vola".into(), b"one".to_vec())
    );
    let followed = c.follow(id, Follow::Branch(b)).await.unwrap();
    assert_eq!(
        (own(&followed), fs::read(&followed).unwrap()),
        ("item.vola".into(), b"two".to_vec())
    );
    // the store's copy gone: put back by that name from a cache holding it
    files::writable(&stored).unwrap();
    fs::remove_file(&stored).unwrap();
    let back = c.check_store().await.unwrap();
    assert!(back.iter().any(|p| p.version == v1 && p.kept.is_none()));
    assert_eq!(fs::read(&stored).unwrap(), b"one");

    // made from the engine's file: `item.vola`, as ever
    let (other, _) = part(&w, &a, b"fcstd", false).await;
    let v = other.summary.latest;
    assert_eq!(
        own(&w.store.layout().file(other.summary.id, v)),
        layout::FILE
    );
}

#[tokio::test]
async fn a_followed_branch_and_main_move_on_in_the_cache() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let a = w.client(&w.ada, "ada").await;
    let (item, path) = part(&w, &a, b"one", true).await;
    let (id, b) = (item.summary.id, first(&item));
    let c = w.client(&bea, "bea").await;
    let followed = c.follow(id, Follow::Branch(b)).await.unwrap();
    assert_eq!(fs::read(&followed).unwrap(), b"one");
    assert!(!writable(&followed));
    assert!(matches!(
        c.follow(id, Follow::Main).await,
        Err(Error::NoMain(_))
    ));

    fs::write(&path, b"two").unwrap();
    let v2 = a.commit(id, b, work("Bracket", true)).await.unwrap();
    let moved = hear(&c, |n| matches!(n, Notice::HeadMoved { .. })).await;
    assert_eq!(
        moved,
        Notice::HeadMoved {
            item: id,
            line: Follow::Branch(b),
            version: v2.id,
            was: item.summary.latest,
            path: followed.clone()
        }
    );
    assert_eq!(fs::read(&followed).unwrap(), b"two");

    w.release(id, v2.id, Level::Production).await;
    let main = c.follow(id, Follow::Main).await.unwrap();
    assert_eq!(fs::read(&main).unwrap(), b"two");
    fs::write(&path, b"three").unwrap();
    let v3 = a.commit(id, b, work("Bracket", true)).await.unwrap();
    // a commit is not main: a Production release is
    w.release(id, v3.id, Level::Prototype).await;
    w.release(id, v3.id, Level::Production).await;
    hear(
        &c,
        |n| matches!(n, Notice::HeadMoved { line: Follow::Main, version, .. } if *version == v3.id),
    )
    .await;
    assert_eq!(fs::read(&main).unwrap(), b"three");
}

#[tokio::test]
async fn locking_a_version_starts_a_branch_and_an_unlocked_one_is_carried_on() {
    let Some(w) = world().await else { return };
    let (cy, dee) = (
        w.person_as("Cy", Role::Editor).await,
        w.person_as("Dee", Role::Editor).await,
    );
    let a = w.client(&w.ada, "ada").await;
    let (item, _) = part(&w, &a, b"one", false).await;
    let (id, v1) = (item.summary.id, item.summary.latest);

    let c = w.client(&cy, "cy").await;
    let (lighter, path) = c.start_branch(id, v1, "Lighter").await.unwrap();
    assert_eq!(lighter.lock.as_ref().unwrap().user.name, "Cy");
    assert_eq!(fs::read(&path).unwrap(), b"one");
    assert!(writable(&path));
    fs::write(&path, b"lighter").unwrap();
    let v2 = c
        .commit(id, lighter.id, work("Bracket", false))
        .await
        .unwrap();
    assert_eq!((v2.branch, v2.parent), (lighter.id, Some(v1)));

    // Dee carries on where Cy left off
    let d = w.client(&dee, "dee").await;
    let path = d.lock(id, lighter.id).await.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"lighter");
    fs::write(&path, b"lighter still").unwrap();
    let v3 = d
        .commit(id, lighter.id, work("Bracket", true))
        .await
        .unwrap();
    assert_eq!(v3.parent, Some(v2.id));
    let e = c.lock(id, lighter.id).await.unwrap_err();
    assert_eq!(e.code(), Some(ErrorCode::Locked));

    fs::write(&path, b"not wanted").unwrap();
    assert!(matches!(
        d.unlock(id, lighter.id, false).await,
        Err(Error::Uncommitted(_))
    ));
    d.unlock(id, lighter.id, true).await.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"lighter still");
    assert!(!writable(&path));
    c.lock(id, lighter.id).await.unwrap();
}

#[tokio::test]
async fn work_on_a_branch_unlocked_from_another_computer_is_kept() {
    let Some(w) = world().await else { return };
    let desktop = http::sign_in(
        &w.server,
        &SignIn {
            email: "ada@example.com".into(),
            password: PASSWORD.into(),
            device_name: "Ada's desktop".into(),
        },
    )
    .await
    .unwrap();
    let a = w.client(&w.ada, "ada").await;
    let (item, path) = part(&w, &a, b"one", true).await;
    let b = first(&item);
    fs::write(&path, b"work not committed").unwrap();
    http::call::<ReleaseLock>(&w.server, &desktop.token, &methods::OnBranch { branch: b })
        .await
        .unwrap();
    let Notice::WorkKept {
        path: kept,
        version,
        ..
    } = hear(&a, |n| matches!(n, Notice::WorkKept { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(version, item.summary.latest);
    assert_eq!(fs::read(&kept).unwrap(), b"work not committed");
    assert_eq!(fs::read(&path).unwrap(), b"one");
    assert!(!writable(&path));

    // the same while the app was closed: told once it connects again
    let (item, path) = part(&w, &a, b"two", true).await;
    let b = first(&item);
    fs::write(&path, b"more work").unwrap();
    drop(a);
    http::call::<ReleaseLock>(&w.server, &desktop.token, &methods::OnBranch { branch: b })
        .await
        .unwrap();
    let a = Client::connect(w.config(&w.ada, "ada", &w.server))
        .await
        .unwrap();
    let Notice::WorkKept { path: kept, .. } =
        hear(&a, |n| matches!(n, Notice::WorkKept { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(fs::read(&kept).unwrap(), b"more work");
}

#[tokio::test]
async fn what_follows_a_branch_opens_with_its_head() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let a = w.client(&w.ada, "ada").await;
    let (part_item, _) = part(&w, &a, b"the bracket", false).await;
    let (part_id, b) = (part_item.summary.id, first(&part_item));
    let mut m = Manifest {
        title: "Frame".into(),
        part_number: Some(common::unique_number()),
        ..Default::default()
    };
    m.references.push(Reference {
        item: part_id,
        version: part_item.summary.latest,
        follows: Some(Follow::Branch(b)),
        kind: RefKind::Component,
        count: 2,
        in_default: None,
        configurations: vec![],
        sets: vec![],
    });
    let (frame, _) = a
        .add_item(NewWork {
            project: w.project,
            kind: ItemKind::Assembly,
            file: w.saved(b"the frame"),
            branch_name: "first".into(),
            work: Work {
                manifest: m,
                ..work("Frame", false)
            },
            copied_from: None,
            uid: None,
            item: None,
        })
        .await
        .unwrap();
    let c = w.client(&bea, "bea").await;
    let path = c
        .open(frame.summary.id, frame.summary.latest)
        .await
        .unwrap();
    let linked = path
        .parent()
        .unwrap()
        .join(layout::link_head(part_id, Follow::Branch(b)));
    assert_eq!(fs::read(linked).unwrap(), b"the bracket");
}

/// A release's outputs are made from what it froze: an
/// assembly following a part's branch, released, then the branch moves on;
/// opened as released, the assembly's link to that branch's head is the
/// version the release holds, while opened as it is it follows the branch.
#[tokio::test]
async fn opened_as_released_what_follows_a_line_is_the_version_the_release_froze() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let a = w.client(&w.ada, "ada").await;
    let (part_item, part_path) = part(&w, &a, b"as released", true).await;
    let (part_id, b) = (part_item.summary.id, first(&part_item));
    let mut m = Manifest {
        title: "Frame".into(),
        part_number: Some(common::unique_number()),
        ..Default::default()
    };
    m.references.push(Reference {
        item: part_id,
        version: part_item.summary.latest,
        follows: Some(Follow::Branch(b)),
        kind: RefKind::Component,
        count: 1,
        in_default: None,
        configurations: vec![],
        sets: vec![],
    });
    let (frame, _) = a
        .add_item(NewWork {
            project: w.project,
            kind: ItemKind::Assembly,
            file: w.saved(b"the frame"),
            branch_name: "first".into(),
            work: Work {
                manifest: m,
                ..work("Frame", false)
            },
            copied_from: None,
            uid: None,
            item: None,
        })
        .await
        .unwrap();
    let (frame_id, f1) = (frame.summary.id, frame.summary.latest);
    let rel = w.release(frame_id, f1, Level::Prototype).await;
    assert!(
        rel.uses.iter().any(|u| u.item == frame_id
            && u.uses == part_id
            && u.version == part_item.summary.latest),
        "the part frozen at the version released: {:?}",
        rel.uses
    );
    // the branch moves on after the release
    fs::write(&part_path, b"moved on").unwrap();
    a.commit(part_id, b, work("Bracket", true)).await.unwrap();

    let c = w.client(&bea, "bea").await;
    let head = |path: &std::path::Path| {
        path.parent()
            .unwrap()
            .join(layout::link_head(part_id, Follow::Branch(b)))
    };
    let now = c.open(frame_id, f1).await.unwrap();
    assert_eq!(fs::read(head(&now)).unwrap(), b"moved on", "as it is");
    let released = c.open_released(&rel, frame_id, f1).await.unwrap();
    assert!(
        released.starts_with(
            c.cache()
                .layout()
                .root()
                .join(pdm_client::outputs::RELEASED)
        )
    );
    assert_eq!(fs::read(&released).unwrap(), b"the frame");
    assert_eq!(fs::read(head(&released)).unwrap(), b"as released");
    // the cache's own head is left as the branch has it
    assert_eq!(fs::read(head(&now)).unwrap(), b"moved on");
    c.forget_released();
    assert!(!released.exists());
}

#[tokio::test]
async fn a_commit_whose_answer_was_lost_is_found_on_the_server() {
    let Some(w) = world().await else { return };
    let a = w.client(&w.ada, "ada").await;
    let (item, path) = part(&w, &a, b"one", true).await;
    let (id, b) = (item.summary.id, first(&item));
    fs::write(&path, b"two").unwrap();
    // an earlier try that went through, its answer lost on the way
    let earlier = VersionId::new();
    let file = w.store.put(id, earlier, &path).unwrap();
    a.call::<CommitVersion>(&CommitTo {
        branch: b,
        commit: Commit {
            merged: None,
            version: earlier,
            parent: Some(item.summary.latest),
            file,
            manifest: Manifest {
                title: "Bracket".into(),
                part_number: Some(common::unique_number()),
                ..Default::default()
            },
            message: String::new(),
            keep_lock: true,
        },
    })
    .await
    .unwrap();
    let v = a.commit(id, b, work("Bracket", true)).await.unwrap();
    assert_eq!(v.id, earlier);
    assert!(a.cache().held(id, earlier).is_some());
    assert_eq!(
        w.store.versions().unwrap().len(),
        2,
        "nothing left of the second try"
    );
    assert!(!a.has_work(id, b).await.unwrap());
}

#[tokio::test]
async fn a_release_lets_go_of_the_branch_standing_on_it_unless_it_holds_work() {
    let Some(w) = world().await else { return };
    let c = w.client(&w.ada, "ada").await;
    let (item, path) = part(&w, &c, b"one", true).await;
    let (id, b) = (item.summary.id, first(&item));
    let v1 = item.summary.latest;
    // work not committed keeps its lock
    fs::write(&path, b"one and a bit").unwrap();
    w.release(id, v1, Level::Prototype).await;
    assert_eq!(c.unlock_released(id, v1).await.unwrap(), None);
    assert!(writable(&path) && locked(&c, id).await);
    // carried on past it: a release of the older version leaves it
    let v2 = c.commit(id, b, work("Bracket", true)).await.unwrap();
    assert_eq!(c.unlock_released(id, v1).await.unwrap(), None);
    assert!(locked(&c, id).await);
    // the version it stands on: let go, read-only
    w.release(id, v2.id, Level::Prototype).await;
    assert_eq!(c.unlock_released(id, v2.id).await.unwrap(), Some(b));
    assert!(!writable(&path) && !locked(&c, id).await);
}

/// Whether the item's first branch is locked, as the server says.
async fn locked(c: &Client, item: ItemId) -> bool {
    c.call::<methods::GetItem>(&methods::OnItem { item })
        .await
        .unwrap()
        .branches[0]
        .lock
        .is_some()
}

#[tokio::test]
async fn a_branch_nothing_was_started_from_is_deleted_with_its_versions() {
    let Some(w) = world().await else { return };
    let cy = w.person_as("Cy", Role::Editor).await;
    let a = w.client(&w.ada, "ada").await;
    let c = w.client(&cy, "cy").await;
    // an item's only branch never goes
    let (lone, _) = part(&w, &a, b"lone", false).await;
    let e = a
        .delete_branch(lone.summary.id, first(&lone), false)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("only branch"), "{e}");

    let (item, _) = part(&w, &a, b"one", false).await;
    let (id, v1) = (item.summary.id, item.summary.latest);
    let (lighter, path) = a.start_branch(id, v1, "Lighter").await.unwrap();
    fs::write(&path, b"lighter").unwrap();
    let v2 = a
        .commit(id, lighter.id, work("Bracket", true))
        .await
        .unwrap();
    // something started from it: refused, saying what
    let e = a.delete_branch(id, first(&item), false).await.unwrap_err();
    assert!(e.to_string().contains("Lighter was started from"), "{e}");
    let (thinner, _) = c.start_branch(id, v2.id, "Thinner").await.unwrap();
    let e = a.delete_branch(id, lighter.id, false).await.unwrap_err();
    assert!(e.to_string().contains("Thinner was started from"), "{e}");
    // someone else's lock: theirs to delete
    let e = a.delete_branch(id, thinner.id, false).await.unwrap_err();
    assert_eq!(e.code(), Some(ErrorCode::Locked));
    c.delete_branch(id, thinner.id, false).await.unwrap();
    // work not committed here goes only when asked
    fs::write(&path, b"lighter still").unwrap();
    assert!(matches!(
        a.delete_branch(id, lighter.id, false).await,
        Err(Error::Uncommitted(_))
    ));
    a.delete_branch(id, lighter.id, true).await.unwrap();
    assert!(!path.exists());
    hear(&c, |n| {
        matches!(n, Notice::Event(h) if matches!(&h.event,
            Event::BranchDeleted { branch, .. } if *branch == lighter.id))
    })
    .await;
    // gone from every list: its branch, its version, the latest
    let got = a
        .call::<methods::GetItem>(&methods::OnItem { item: id })
        .await
        .unwrap();
    assert_eq!(got.branches.len(), 1);
    assert_eq!(got.summary.latest, v1);
    let vs = a
        .call::<methods::ListVersions>(&methods::OnItem { item: id })
        .await
        .unwrap();
    assert_eq!(vs.iter().map(|v| v.id).collect::<Vec<_>>(), [v1]);
    // nothing carries on from it
    let e = a.lock(id, lighter.id).await.unwrap_err();
    assert!(e.to_string().contains("was deleted"), "{e}");
    let e = a.start_branch(id, v2.id, "Again").await.unwrap_err();
    assert!(e.to_string().contains("deleted"), "{e}");

    // its name is free again; released or used, a branch stays
    let (wider, path) = a.start_branch(id, v1, "Lighter").await.unwrap();
    fs::write(&path, b"wider").unwrap();
    let v3 = a.commit(id, wider.id, work("Bracket", true)).await.unwrap();
    let mut uses = work("Frame", false);
    uses.manifest.references = vec![Reference {
        item: id,
        version: v3.id,
        follows: None,
        kind: RefKind::Component,
        count: 1,
        in_default: None,
        configurations: vec![],
        sets: vec![],
    }];
    a.add_item(NewWork {
        project: w.project,
        kind: ItemKind::Assembly,
        file: w.saved(b"frame"),
        branch_name: "first".into(),
        work: uses,
        copied_from: None,
        uid: None,
        item: None,
    })
    .await
    .unwrap();
    let e = a.delete_branch(id, wider.id, false).await.unwrap_err();
    assert!(e.to_string().contains("Frame v"), "{e}");
    let (kept, path) = a.start_branch(id, v1, "Kept").await.unwrap();
    fs::write(&path, b"kept").unwrap();
    let v5 = a.commit(id, kept.id, work("Bracket", false)).await.unwrap();
    w.release(id, v5.id, Level::Prototype).await;
    let e = a.delete_branch(id, kept.id, false).await.unwrap_err();
    assert!(e.to_string().contains("is released as"), "{e}");
}
