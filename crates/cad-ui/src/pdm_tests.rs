//! The app's PDM side against a live server (`pdm-testing`: a
//! throwaway Postgres), with the mock kernel: signing in, adding a part,
//! committing, opening a version read-only, locks. Without Postgres the
//! tests say they were skipped.

use crate::app_state::AppState;
use crate::files::tests::{run, scratch, state};
use crate::pdm_docs::{Access, CommitState, Line};
use crate::pdm_state::Link;
use cad_brand::pdm;
use cad_core::document::OriginPlane;
use pdm_client::http;
use pdm_client::store::Store;
use pdm_protocol::methods::{AddProject, AddUser, SetRole as SetRoleMethod};
use pdm_protocol::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) const PASSWORD: &str = "correct horse battery";

/// A live server with an organisation, Ada its admin, a project, and the
/// store's folder.
pub(crate) struct Server {
    /// Runs the server; dropped with the test.
    _rt: tokio::runtime::Runtime,
    pub url: String,
    pub ada: Session,
    pub project: ProjectId,
    pub store: PathBuf,
    pub dir: PathBuf,
}

pub(crate) fn server() -> Option<Server> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let tmp = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/tmp"));
    std::fs::create_dir_all(&tmp).unwrap();
    let Some(pool) = rt.block_on(pdm_testing::database(&tmp)) else {
        eprintln!("skipped: no Postgres for the tests (see pdm-testing)");
        return None;
    };
    let addr = rt.block_on(pdm_testing::serve(pool));
    let url = format!("http://{addr}");
    let srv = pdm_client::Server::parse(&url).unwrap();
    let dir = scratch("pdm");
    let store = dir.join("store");
    let ada = rt
        .block_on(http::setup(
            &srv,
            &Setup {
                org_name: "Acme Engineering".into(),
                email: "ada@example.com".into(),
                name: "Ada Lovelace".into(),
                password: PASSWORD.into(),
                device_name: "Ada's laptop".into(),
                store_location: store.display().to_string(),
                secret: None,
            },
        ))
        .unwrap();
    let project = rt
        .block_on(http::call::<AddProject>(
            &srv,
            &ada.token,
            &NewProject {
                name: "Pump Line".into(),
            },
        ))
        .unwrap()
        .id;
    Store::create(&store, ada.me.org.store).unwrap();
    Some(Server {
        _rt: rt,
        url,
        ada,
        project,
        store,
        dir,
    })
}

impl Server {
    /// Someone else in the project, signed in elsewhere.
    pub(crate) fn person(&self, name: &str, role: Role) -> Session {
        let srv = pdm_client::Server::parse(&self.url).unwrap();
        let email = format!("{}@example.com", name.to_lowercase());
        let user = self
            ._rt
            .block_on(http::call::<AddUser>(
                &srv,
                &self.ada.token,
                &NewUser {
                    email: email.clone(),
                    name: name.into(),
                    password: PASSWORD.into(),
                    admin: false,
                },
            ))
            .unwrap();
        self._rt
            .block_on(http::call::<SetRoleMethod>(
                &srv,
                &self.ada.token,
                &SetRole {
                    project: self.project,
                    user: user.id,
                    role,
                },
            ))
            .unwrap();
        self._rt
            .block_on(http::sign_in(
                &srv,
                &SignIn {
                    email,
                    password: PASSWORD.into(),
                    device_name: format!("{name}'s computer"),
                },
            ))
            .unwrap()
    }

    /// The release outputs helper (`cad --outputs`) beside `app`, on
    /// its cache `cache`, which the app holds: another process in life,
    /// here another state in this one (the cache's lock is per open file).
    /// It signs in as the app's computer does, from the keychain they
    /// share, as the real one does from the system's, and is the maker
    /// before it is connected, as `run_outputs` has it: made the maker once
    /// online, it was never seen to ask for its list too early.
    pub(crate) fn helper(&self, app: &AppState, cache: &str) -> AppState {
        let mut s = state();
        s.pdm.helper = true;
        s.pdm.keychain = app.pdm.keychain.clone();
        for (k, v) in [
            ("pdm.server", self.url.clone()),
            ("pdm.store", self.store.display().to_string()),
            ("pdm.cache", self.dir.join(cache).display().to_string()),
        ] {
            run(&mut s, "settings.set", json!({ "key": k, "value": v })).unwrap();
        }
        s.pdm_become_maker();
        run(
            &mut s,
            "settings.set",
            json!({ "key": "pdm.enabled", "value": true }),
        )
        .unwrap();
        wait(&mut s, "the helper online", |s| s.pdm.online());
        s
    }

    /// An app signed in as `email`, its cache `cache`.
    pub(crate) fn app(&self, email: &str, cache: &str) -> AppState {
        let mut s = crate::files::tests::state();
        for (k, v) in [
            ("pdm.server", self.url.clone()),
            ("pdm.store", self.store.display().to_string()),
            ("pdm.cache", self.dir.join(cache).display().to_string()),
        ] {
            run(&mut s, "settings.set", json!({ "key": k, "value": v })).unwrap();
        }
        run(
            &mut s,
            "settings.set",
            json!({ "key": "pdm.enabled", "value": true }),
        )
        .unwrap();
        assert_eq!(s.pdm.link, Link::SignedOut);
        run(
            &mut s,
            "pdm.sign_in",
            json!({ "email": email, "password": PASSWORD }),
        )
        .unwrap();
        wait(&mut s, "online", |s| {
            s.pdm.online() && s.pdm.projects_loaded
        });
        s
    }
}

/// Ticks until `done`, or fails after a while.
pub(crate) fn wait(s: &mut AppState, what: &str, done: impl Fn(&AppState) -> bool) {
    // far longer than any of it takes, for a computer busy with other tests
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(s) {
        assert!(
            Instant::now() < deadline,
            "waited too long for {what} (link {:?}, status {:?}, last error {:?}, toasts {:?}, committing {:?}, after save {:?}, link {:?})",
            s.pdm.link,
            s.status,
            s.pdm.last_error,
            s.toasts
                .iter()
                .map(|t| (&t.title, &t.detail))
                .collect::<Vec<_>>(),
            s.pdm.docs.committing,
            s.pdm.docs.after_save,
            s.pdm_active_link(),
        );
        s.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A sketch made and kept: one undo step, a change.
pub(crate) fn change(s: &mut AppState) {
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .to_string();
    run(s, "selection.set", json!({ "object": top })).unwrap();
    run(s, "sketch.new", Value::Null).unwrap();
    run(s, "sketch.exit", Value::Null).unwrap();
}

/// The active document's link.
fn link(s: &AppState) -> crate::pdm_docs::DocLink {
    s.pdm_active_link().cloned().expect("a PDM document")
}

/// Adds the active part to the project as `title`: its first commit. Each
/// title its own part number, as no two items share one (an Add giving
/// one another item holds is refused).
pub(crate) fn add(s: &mut AppState, srv: &Server, title: &str) -> ItemId {
    let doc = s.active().unwrap().id;
    let number = match title {
        "Pump Housing" => "PL-1001".to_owned(),
        t => format!("PL-{}", t.to_uppercase().replace(' ', "-")),
    };
    run(
        s,
        "pdm.add",
        json!({
            "doc": doc.0,
            "project": srv.project,
            "title": title,
            "part_number": number,
            "message": "First",
            "keep_lock": true,
        }),
    )
    .unwrap();
    wait(s, "the item added", |s| {
        s.pdm_active_link().is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    link(s).item
}

#[test]
fn signing_in_lists_the_projects_and_says_who() {
    let Some(srv) = server() else { return };
    let s = srv.app("ada@example.com", "ada");
    assert_eq!(s.pdm.org_name(), Some("Acme Engineering"));
    assert_eq!(
        s.pdm
            .projects
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Pump Line"]
    );
    assert!(s.pdm.org_admin());
    // who it is, kept for a start away from the server
    assert_eq!(
        s.settings.pdm.me.as_ref().map(|m| m.user.name.as_str()),
        Some("Ada Lovelace")
    );
}

/// What the user has locked, asked for as the connection is made again, is
/// read on the new one: the answer to the first goes with its connection.
#[test]
fn what_is_locked_is_read_again_on_a_new_connection() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    wait(&mut s, "what is locked", |s| s.pdm.browse.mine.is_some());
    s.pdm.browse.mine = None;
    s.pdm_load_mine();
    s.pdm_connect();
    wait(&mut s, "what is locked, again", |s| {
        s.pdm.browse.mine.is_some()
    });
}

#[test]
fn signing_in_wrongly_says_so_and_stays_signed_out() {
    let Some(srv) = server() else { return };
    let mut s = state();
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pdm.server", "value": srv.url }),
    )
    .unwrap();
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pdm.enabled", "value": true }),
    )
    .unwrap();
    run(
        &mut s,
        "pdm.sign_in",
        json!({ "email": "ada@example.com", "password": "nope" }),
    )
    .unwrap();
    wait(&mut s, "the refusal", |s| s.pdm.sign_in_error.is_some());
    assert_eq!(s.pdm.link, Link::SignedOut);
    assert_eq!(
        s.pdm.sign_in_error.as_ref().map(|e| e.english()).as_deref(),
        Some(
            "That email and password do not match. If you were invited, join with your invitation link first. If you forgot your password, ask an admin."
        )
    );
}

#[test]
fn a_part_added_is_its_working_copy_and_a_commit_lets_the_lock_go() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    let l = link(&s);
    assert!(matches!(l.line, Line::Branch(_)));
    assert!(matches!(s.pdm_access(doc), Access::Editing { .. }));
    // its name is its title, though its file is item.vola
    assert_eq!(s.active().unwrap().state.label, "Pump Housing");
    let path = s.active().unwrap().state.path.clone().unwrap();
    assert!(path.ends_with("item.vola"));
    assert!(s.pdm_in_cache(&path));
    wait(&mut s, "the item's versions", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    // nothing changed since v1: nothing to commit, and its button says so
    assert!(!s.pdm_has_changes(doc));
    assert!(run(&mut s, "pdm.commit", Value::Null).is_err());
    let cs = s.pdm_commit_state(doc);
    assert_eq!(
        cs,
        CommitState::Done(cad_words::Text::verbatim(concat!(
            "Added to ",
            pdm!(),
            " as v1"
        )))
    );
    assert_eq!(cs.label(), "Nothing to Commit");

    change(&mut s);
    assert!(s.pdm_has_changes(doc));
    assert_eq!(s.pdm_changes(doc).len(), 1);
    assert_eq!(s.pdm_commit_state(doc).label(), "Commit 1 Change");
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "A sketch on top", "keep_lock": false }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&doc)
    });
    // saved and committed: nothing unsaved, the branch unlocked, read-only
    assert!(!s.has_unsaved_work(s.active().unwrap()));
    assert!(matches!(s.pdm_access(doc), Access::Unlocked { .. }));
    assert!(!s.pdm_has_changes(doc));
    let v2 = s.pdm.details[&item].versions[1].clone();
    assert_eq!(v2.number, 2);
    assert_eq!(v2.message, "A sketch on top");
    assert_eq!(
        s.pdm_commit_state(doc),
        CommitState::Done(cad_words::Text::verbatim("Committed v2"))
    );
    assert_eq!(v2.manifest.title, "Pump Housing");
    assert_eq!(v2.manifest.part_number.as_deref(), Some("PL-1001"));

    // a tool on it is refused and nothing offers itself:
    // its banner carries the branch on, the main choice, or starts a new one
    let r = run(&mut s, "sketch.new", Value::Null);
    assert!(r.is_err(), "not locked: refused");
    assert!(s.pdm.view.popover.is_none(), "no lock offered");
    let carry = s.pdm_carry_of(doc);
    assert_eq!(carry, link(&s).branch());
    let se = s.pdm_start_editing(doc, item, v2.id, carry);
    assert_eq!(
        se.choices
            .iter()
            .map(|c| (c.cmd, c.main))
            .collect::<Vec<_>>(),
        [("pdm.lock", true), ("pdm.branch", false)]
    );
    assert!(se.choices[0].head.starts_with("Continue "));
    // the lock beside Draft: carried on
    run(&mut s, "pdm.lock", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "the lock", |s| {
        matches!(s.pdm_access(doc), Access::Editing { .. })
    });
}

/// On the app's own engine, which saves `.vola` alone, an item's file is `item.vola`: Add saves
/// the part as one, and its working copy and each version, in the cache and in the store, are
/// named so; commits go as on the engine.
#[test]
fn on_cads_engine_an_items_file_is_of_its_files() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    assert_eq!(s.active().unwrap().state.label, "Pump Housing");
    let path = s.active().unwrap().state.path.clone().unwrap();
    assert!(path.ends_with("item.vola"), "{path:?}");
    assert!(s.pdm_in_cache(&path));
    assert!(matches!(s.pdm_access(doc), Access::Editing { .. }));
    let in_store = |s: &AppState, n: usize| {
        let v = s.pdm.details[&item].versions[n].id;
        srv.store.join(item.0.to_string()).join(v.0.to_string())
    };
    wait(&mut s, "v1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    assert!(in_store(&s, 0).join("item.vola").is_file());
    change(&mut s);
    assert_eq!(s.pdm_commit_state(doc).label(), "Commit 1 Change");
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "A sketch on top", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&doc)
    });
    assert!(in_store(&s, 1).join("item.vola").is_file());
    assert_eq!(
        s.active().unwrap().state.path.as_deref(),
        Some(path.as_path())
    );
    assert!(!s.has_unsaved_work(s.active().unwrap()));
    assert!(
        !s.toasts.iter().any(|t| t.title.contains("not saved")),
        "{:?}",
        s.toasts.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
}

/// Quitting with a change to an item lists it by its title and version,
/// as its tab names it, not its file's folder in the cache.
#[test]
fn quitting_lists_an_item_by_its_version_not_its_folder() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    wait(&mut s, "the item's versions", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    change(&mut s);
    let t = crate::files::Target::Part(doc);
    assert_eq!(s.unsaved_targets(), vec![t]);
    assert_eq!(s.target_name(t), "Pump Housing");
    assert_eq!(
        s.target_place(t),
        crate::files::Place::Version {
            branch: None,
            version: "v1".into()
        }
    );
}

#[test]
fn a_version_opens_read_only_and_locking_it_starts_a_branch() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    change(&mut s);
    let doc = s.active().unwrap().id;
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "Second", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
    });
    let v1 = s.pdm.details[&item].versions[0].id;
    run(
        &mut s,
        "pdm.open_version",
        json!({ "item": item, "version": v1 }),
    )
    .unwrap();
    wait(&mut s, "v1 open", |s| {
        s.pdm_active_link()
            .is_some_and(|l| l.version == v1 && l.line == Line::Version)
    });
    let old = s.active().unwrap().id;
    assert_ne!(old, doc, "two versions of one item, side by side");
    // opened again while it is open: its tab shows, and Open does not stay
    // Opening…
    run(
        &mut s,
        "pdm.open_version",
        json!({ "item": item, "version": v1 }),
    )
    .unwrap();
    wait(&mut s, "opened again", |s| {
        !s.pdm.docs.opening.contains(&item)
    });
    assert_eq!(s.active().unwrap().id, old);
    // both are open, as the versions graph marks them: v1 as committed,
    // the working copy (no changes since v2) as v2
    let v2 = s.pdm.details[&item].versions[1].id;
    assert_eq!(
        s.pdm_open_of(item, None),
        ([v1, v2].into_iter().collect(), Default::default())
    );
    // This Part marks its own document's alone
    assert_eq!(
        s.pdm_open_of(item, Some(old)),
        ([v1].into_iter().collect(), Default::default())
    );
    assert_eq!(s.active().unwrap().state.label, "Bracket");
    assert!(matches!(s.pdm_access(old), Access::Committed));
    assert!(run(&mut s, "file.save", json!({ "doc": old.0 })).is_err());
    // a body's mass typed over is refused as a tool is
    let why = run(&mut s, "evaluate.body_mass", json!({ "body": "Pad" })).unwrap_err();
    assert!(why.contains("Start a new branch"), "{why}");
    // and a variable typed and kept by a click, past the command gate:
    // its field stays open saying why
    s.commit_variable_field(
        crate::part_state::PartField::NewVariable(Some("w".into())),
        "40".into(),
        false,
    );
    let d = s.active().unwrap();
    let why = d.pane.variable_error.clone().unwrap_or_default();
    assert!(why.contains("Start a new branch"), "{why}");
    assert!(d.pane.typing.is_some());
    assert!(d.state.variables().is_empty());
    s.active_mut().unwrap().pane.typing = None;
    run(&mut s, "pdm.dismiss", json!({})).unwrap();
    // its lock never starts a branch by itself: Start Editing, a new
    // branch from v1 the main choice (v1 is behind its branch's latest),
    // carrying the branch on at v2 beside it
    run(&mut s, "pdm.lock", json!({ "doc": old.0 })).unwrap();
    let Some(crate::pdm_dialogs::Popover::StartEditing {
        item: on,
        from,
        carry,
        ..
    }) = s.pdm.view.popover.clone()
    else {
        panic!("Start Editing")
    };
    let se = s.pdm_start_editing(old, on, from, carry);
    assert_eq!(
        se.choices
            .iter()
            .map(|c| (c.cmd, c.main))
            .collect::<Vec<_>>(),
        // the first branch is locked here (v2 committed keeping the lock):
        // carried on by opening its working copy (whose
        // own commit gave this and expected Lock: never run)
        [("pdm.open_branch_head", false), ("pdm.branch", true)]
    );
    // New Branch asks for its name, the field empty, and will not start
    // without one
    run(&mut s, "pdm.branch", json!({ "doc": old.0 })).unwrap();
    assert!(matches!(
        s.pdm.view.popover,
        Some(crate::pdm_dialogs::Popover::StartBranch { .. })
    ));
    assert_eq!(s.pdm.view.text("branch.name"), "");
    assert!(run(&mut s, "pdm.branch", json!({ "doc": old.0 })).is_err());
    run(
        &mut s,
        "pdm.branch",
        json!({ "doc": old.0, "name": "longer-flange" }),
    )
    .unwrap();
    wait(&mut s, "the branch", |s| {
        matches!(s.pdm_access(old), Access::Editing { .. })
    });
    // the same document, its working copy now: saved there, by name
    let l = s.pdm_link(old).unwrap().clone();
    assert_eq!(l.version, v1);
    // nothing committed on it yet: its own row is what is open, not v1,
    // which is the first branch's
    assert_eq!(
        s.pdm_open_of(item, None),
        (
            [v2].into_iter().collect(),
            [l.branch().unwrap()].into_iter().collect()
        )
    );
    assert!(s.pdm_working_of(item).is_empty());
    change(&mut s);
    // changed: its branch's work is what is open, not v1
    assert_eq!(
        s.pdm_open_of(item, None),
        (
            [v2].into_iter().collect(),
            [l.branch().unwrap()].into_iter().collect()
        )
    );
    run(&mut s, "file.save", json!({ "doc": old.0 })).unwrap();
    assert!(!s.has_unsaved_work(s.active().unwrap()));
    assert_eq!(s.active().unwrap().state.label, "Bracket");
    let d = s.pdm.details[&item].item.clone();
    assert!(d.is_none_or(|i| i.branches.iter().any(|b| b.name == "longer-flange")));
}

/// The PDM's tab's graph selects every row, a row of work too, and starts
/// on the work here once it has a row, as its picture does; a pick goes
/// once its row does. This Part's selects nothing.
#[test]
fn the_tabs_graph_selects_a_row_of_work_and_starts_on_it() {
    use crate::pdm_view::Pick;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    let doc = s.active().unwrap().id;
    let l = link(&s);
    let (v1, branch) = (l.version, l.branch().unwrap());
    run(&mut s, "pdm.ui", json!({ "what": "select", "item": item })).unwrap();
    wait(&mut s, "its versions and its lock", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.item.is_some() && d.version(v1).is_some())
            && s.pdm
                .summary(item)
                .is_some_and(|x| s.pdm_work_here(x).is_some())
    });
    // nothing changed: the newest version, the work's head, is its row
    assert_eq!(s.pdm_picked(item), None);
    assert_eq!(s.pdm_pick(item), Some(Pick::Version(v1)));
    // changed: its row of work
    change(&mut s);
    assert_eq!(s.pdm_pick(item), Some(Pick::Work(branch)));
    // a version picked, then the row of work, never both
    let ui = json!({ "what": "version", "version": v1 });
    run(&mut s, "pdm.ui", ui).unwrap();
    assert_eq!(s.pdm_pick(item), Some(Pick::Version(v1)));
    let ui = json!({ "what": "version", "work": branch });
    run(&mut s, "pdm.ui", ui).unwrap();
    assert_eq!(s.pdm_picked(item), Some(Pick::Work(branch)));
    assert_eq!(s.pdm.view.version, None);
    // committed: its row is gone, the pick with it, and the newest version
    // is the work's row again
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "Second", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "the commit read back", |s| {
        let latest = s.pdm.summary(item).map(|x| x.latest);
        !s.pdm.docs.committing.contains(&doc)
            && latest.is_some_and(|v| v != v1)
            && s.pdm
                .details
                .get(&item)
                .is_some_and(|d| latest.is_some_and(|v| d.version(v).is_some()))
    });
    let v2 = s.pdm.summary(item).unwrap().latest;
    assert_eq!(s.pdm_picked(item), None);
    assert_eq!(s.pdm_pick(item), Some(Pick::Version(v2)));
}

/// What shows is display-only in the PDM. On
/// a version read-only, it can be changed and taken back and asks for
/// nothing: no lock offered, no Edited mark, no question on close. On a
/// working copy, Undo has it but Commit neither offers itself for it nor
/// lists it; a Save writes it, its hash noted so
/// the file is still no work to commit; a real change takes what shows
/// along.
#[test]
fn hiding_and_showing_in_pdm_is_never_a_change() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    let doc = s.active().unwrap().id;
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .clone();
    let hide = json!({ "object": top.to_string() });
    let path = s.active().unwrap().state.path.clone().unwrap();
    let file = std::fs::read(&path).unwrap();

    // the working copy: possible, and undone as ever
    run(&mut s, "selection.hide", hide.clone()).unwrap();
    s.settle();
    assert!(!s.active().unwrap().visible(&top));
    assert_eq!(s.active().unwrap().state.undo[0], "Hide");
    run(&mut s, "view.toggle_planes", Value::Null).unwrap();
    s.settle();
    assert!(!s.has_unsaved_work(s.active().unwrap()), "no Edited mark");
    assert!(!s.pdm_has_changes(doc), "Nothing to commit");
    assert!(s.pdm_changes(doc).is_empty());
    assert_eq!(s.pdm_commit_state(doc).label(), "Nothing to Commit");
    let why = run(&mut s, "pdm.commit", json!({ "doc": doc.0 })).unwrap_err();
    assert!(why.starts_with("Nothing to commit"), "{why}");
    // Save writes what shows, noted as no work to commit
    run(&mut s, "file.save", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "the save noted as what shows", |_| {
        pdm_client::cache::only_shown_saved(&path)
    });
    assert_ne!(std::fs::read(&path).unwrap(), file, "written");
    assert!(!s.pdm_has_changes(doc), "still nothing to commit");
    run(&mut s, "view.toggle_planes", Value::Null).unwrap();
    run(&mut s, "edit.undo", Value::Null).unwrap();
    s.settle();
    assert!(s.active().unwrap().visible(&top), "Undo took it back");
    assert!(!s.pdm_has_changes(doc));

    // a real change: only it is listed, and what shows goes with the commit
    run(&mut s, "selection.hide", hide.clone()).unwrap();
    s.settle();
    change(&mut s);
    assert!(s.has_unsaved_work(s.active().unwrap()));
    let changes = s.pdm_changes(doc);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(!changes.iter().any(|c| c == "Hide"), "{changes:?}");
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "Second", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
    });
    assert_ne!(std::fs::read(&path).unwrap(), file);

    // a version read-only
    let v1 = s.pdm.details[&item].versions[0].id;
    run(
        &mut s,
        "pdm.open_version",
        json!({ "item": item, "version": v1 }),
    )
    .unwrap();
    wait(&mut s, "v1 open", |s| {
        s.pdm_active_link()
            .is_some_and(|l| l.version == v1 && l.line == Line::Version)
    });
    let old = s.active().unwrap().id;
    assert!(matches!(s.pdm_access(old), Access::Committed));
    // nothing to undo says so; it offers no lock for it
    let why = run(&mut s, "edit.undo", Value::Null).unwrap_err();
    assert_eq!(why, "There is nothing to undo");
    assert!(s.pdm.view.popover.is_none(), "no lock offered");
    run(&mut s, "selection.hide", hide).unwrap();
    run(&mut s, "view.toggle_planes", Value::Null).unwrap();
    s.settle();
    assert!(!s.active().unwrap().visible(&top), "it can be hidden");
    assert!(s.pdm.view.popover.is_none(), "no lock offered");
    assert!(!s.has_unsaved_work(s.active().unwrap()), "no Edited mark");
    // taken back and made again, as on a working copy
    run(&mut s, "view.toggle_planes", Value::Null).unwrap();
    run(&mut s, "edit.undo", Value::Null).unwrap();
    s.settle();
    assert!(s.active().unwrap().visible(&top), "Undo took it back");
    run(&mut s, "edit.redo", Value::Null).unwrap();
    s.settle();
    assert!(!s.active().unwrap().visible(&top), "Redo made it again");
    assert!(s.pdm.view.popover.is_none(), "no lock offered");
    assert!(!s.has_unsaved_work(s.active().unwrap()), "no Edited mark");
    assert!(run(&mut s, "file.save", json!({ "doc": old.0 })).is_err());
    run(&mut s, "file.close", json!({ "doc": old.0 })).unwrap();
    assert!(s.confirm_close.is_none(), "no question");
    assert!(s.doc(old).is_none(), "closed");
}

/// Bookmarks in place of folders : an item filed into a nested bookmark, a
/// project's top listing only what none of its bookmarks holds, the item
/// found where it is, ticked into a second bookmark and out again; the
/// Search page finds it, and its search kept as a Smart Bookmark.
#[test]
fn an_item_is_bookmarked_found_where_it_is_and_searched_for() {
    use crate::pdm_browse::{children, marks_of, unbookmarked};
    use crate::pdm_view::Page;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let doc = s.active().unwrap().id;
    run(
        &mut s,
        "pdm.add",
        json!({
            "doc": doc.0,
            "project": srv.project,
            "bookmark": "Housing/Castings",
            "title": "Bracket",
            "part_number": "PL-1001",
            "message": "First",
            "keep_lock": true,
        }),
    )
    .unwrap();
    wait(&mut s, "the item added", |s| {
        s.pdm_active_link().is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    let item = link(&s).item;
    run(&mut s, "pdm.show", json!({ "project": srv.project })).unwrap();
    wait(&mut s, "the project's list and its bookmarks", |s| {
        s.pdm.summary(item).is_some() && marks_of(&s.pdm.browse.bookmarks, item).len() == 1
    });
    // the project's top holds Housing, Housing holds Castings, Castings the
    // item: the top lists none of its items
    let bms = s.pdm.browse.bookmarks.clone();
    let tops = children(&bms, srv.project, None);
    assert_eq!(
        tops.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["Housing"]
    );
    let castings = children(&bms, srv.project, Some(tops[0].id));
    assert_eq!(castings[0].name, "Castings");
    assert_eq!(castings[0].items, [item]);
    let list = s.pdm.lists[&srv.project].clone();
    assert!(unbookmarked(&list, &bms, srv.project).is_empty());
    // found where it is: its bookmark, it picked, its versions read for
    // the island beside
    run(&mut s, "pdm.show", json!({ "page": "recent" })).unwrap();
    assert_eq!(s.pdm.view.selected, None);
    run(&mut s, "pdm.ui", json!({ "what": "reveal", "item": item })).unwrap();
    assert_eq!(
        s.pdm.view.page,
        Page::Bookmark {
            bookmark: castings[0].id
        }
    );
    // the sidebar opens to it: its project, and Housing that holds it
    assert!(s.pdm.view.open_projects.contains(&srv.project));
    assert!(s.pdm.browse.open.contains(&tops[0].id));
    assert_eq!(s.pdm.view.selected, Some(item));
    wait(&mut s, "its versions", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| !d.versions.is_empty())
    });
    // a version picked in its graph is forgotten when another item is
    let v1 = s.pdm.details[&item].versions[0].id;
    run(
        &mut s,
        "pdm.ui",
        json!({ "what": "version", "version": v1 }),
    )
    .unwrap();
    assert_eq!(s.pdm.view.version, Some(v1));
    run(&mut s, "pdm.ui", json!({ "what": "select" })).unwrap();
    assert_eq!(s.pdm.view.version, None);
    // a second bookmark: made with it in it, from the Bookmark… popover
    run(
        &mut s,
        "pdm.bookmark",
        json!({ "item": item, "at": [0, 0] }),
    )
    .unwrap();
    assert!(matches!(
        s.pdm.view.popover,
        Some(crate::pdm_dialogs::Popover::Bookmarks { .. })
    ));
    run(
        &mut s,
        "pdm.bookmark_new",
        json!({ "item": item, "project": srv.project, "name": "Friday review" }),
    )
    .unwrap();
    wait(&mut s, "in two bookmarks", |s| {
        marks_of(&s.pdm.browse.bookmarks, item).len() == 2
    });
    // taken out of Castings: its top lists it again
    run(
        &mut s,
        "pdm.bookmark",
        json!({ "item": item, "bookmark": "Castings", "on": false }),
    )
    .unwrap();
    wait(&mut s, "out of Castings", |s| {
        marks_of(&s.pdm.browse.bookmarks, item)
            .iter()
            .all(|b| b.name != "Castings")
            && !s.pdm.browse.loading
    });
    let bms = s.pdm.browse.bookmarks.clone();
    let list = s.pdm.lists[&srv.project].clone();
    assert!(
        unbookmarked(&list, &bms, srv.project).is_empty(),
        "still in Friday review"
    );
    // its right-click offers Remove from the bookmark shown
    let menu = s.pdm_browse_menu(
        "item",
        &json!({ "item": item, "bookmark": "Friday review" }),
    );
    assert!(menu.iter().any(|e| matches!(
        e,
        crate::menus::MenuEntry::Item(m) if m.label == "Remove from Friday review"
    )));
    // the Search page finds it by its part number, across every project
    run(&mut s, "pdm.find", json!({ "q": "pl-10" })).unwrap();
    assert_eq!(s.pdm.view.page, Page::Search);
    wait(&mut s, "found", |s| {
        s.pdm
            .browse
            .found
            .as_ref()
            .is_some_and(|f| f.items.iter().any(|x| x.id == item))
            && !s.pdm.browse.searching
    });
    // Enter there picks the first it found
    s.pdm.view.selected = None;
    assert_eq!(s.pdm_modal_key("enter", None, "enter"), Some(true));
    let first = s.pdm.browse.found.as_ref().unwrap().items[0].id;
    assert_eq!(s.pdm.view.selected, Some(first));
    run(&mut s, "pdm.find", json!({ "q": "pl-10" })).unwrap();
    // a part shown in its place by a command: its keys are the part's, the
    // box behind it closed; found again, the page shows again, though it
    // was left on Search
    assert!(s.pdm.view.field.is_some());
    // (the click that left the page closed its Bookmarks popover)
    s.pdm.view.popover = None;
    s.start_page = false;
    assert_eq!(
        s.pdm_modal_key("e", Some('e'), "e"),
        None,
        "{:?} {:?}",
        s.pdm.view.dialog,
        s.pdm.view.popover
    );
    assert!(s.pdm.view.field.is_none());
    run(&mut s, "pdm.find", Value::Null).unwrap();
    assert!(s.start_page && s.pdm.view.field.is_some());
    // kept as a Smart Bookmark: under its project, the page its search
    run(
        &mut s,
        "pdm.search",
        json!({ "toggle": { "facet": "kind", "value": "part" } }),
    )
    .unwrap();
    run(
        &mut s,
        "pdm.search_save",
        json!({ "name": "Brackets", "project": srv.project }),
    )
    .unwrap();
    wait(&mut s, "the Smart Bookmark", |s| {
        s.pdm
            .browse
            .bookmarks
            .iter()
            .any(|b| b.name == "Brackets" && b.search.is_some())
            && s.pdm.browse.smart.is_some()
    });
    let (smart, changed) = s.pdm_smart_open().map(|(b, c)| (b.clone(), c)).unwrap();
    assert!(!changed);
    let kept = smart.search.clone().unwrap();
    assert_eq!(kept.q, "pl-10");
    assert_eq!(kept.kinds, [pdm_protocol::ItemKind::Part]);
    // a filter more: changed, Save Changes keeps it
    run(
        &mut s,
        "pdm.search",
        json!({ "toggle": { "facet": "state", "value": "draft" } }),
    )
    .unwrap();
    assert!(s.pdm_smart_open().unwrap().1);
}

#[test]
fn a_branch_started_lets_go_of_its_own_unless_kept() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    let a = link(&s).branch().unwrap();
    // a branch's newest version is the branch: its tab
    let open_v = |s: &mut AppState, n: usize| {
        let v = s.pdm.details[&item].versions[n - 1].id;
        run(s, "pdm.open_version", json!({ "item": item, "version": v })).unwrap();
        wait(s, "the version open", |s| {
            s.pdm_active_link().is_some_and(|l| l.version == v)
        });
        s.active().unwrap().id
    };
    // v1, locked here: a branch from it lets it go by default
    wait(&mut s, "v1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let v1 = open_v(&mut s, 1);
    run(&mut s, "pdm.branch", json!({ "doc": v1.0 })).unwrap();
    assert!(matches!(
        s.pdm.view.popover,
        Some(crate::pdm_dialogs::Popover::StartBranch {
            keep_lock: false,
            ..
        })
    ));
    let from = s.pdm_link(v1).unwrap().version;
    assert_eq!(s.pdm_branch_leaves(item, from), Some(a));
    run(&mut s, "pdm.branch", json!({ "doc": v1.0, "name": "b" })).unwrap();
    wait(
        &mut s,
        "b in its tab",
        |s| matches!(s.pdm_access(v1), Access::Editing { branch } if branch != a),
    );
    let b = s.pdm_link(v1).unwrap().branch().unwrap();
    wait(&mut s, "a unlocked on the server", |s| {
        s.pdm_locked_branches(item).len() == 1
    });
    assert_eq!(s.pdm_locked_branches(item)[0].0, b);

    // b's v2, kept: both stay locked, offered by their latest versions
    change(&mut s);
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": v1.0, "message": "On b", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&v1)
    });
    let v2 = open_v(&mut s, 2);
    run(&mut s, "pdm.branch", json!({ "doc": v2.0 })).unwrap();
    run(&mut s, "pdm.dialog", json!({ "what": "keep_lock" })).unwrap();
    assert!(matches!(
        s.pdm.view.popover,
        Some(crate::pdm_dialogs::Popover::StartBranch {
            keep_lock: true,
            ..
        })
    ));
    // named, then Enter: the popover's Start Branch, with its switch
    if let Some(f) = s.pdm.view.field.as_mut() {
        f.buf = crate::text_field::TextField::new("c".to_owned(), false);
    }
    s.pdm_dialog_key("enter", "enter");
    wait(&mut s, "c, b kept", |s| {
        matches!(s.pdm_access(v2), Access::Editing { branch } if branch != b)
            && s.pdm_locked_branches(item).len() == 2
    });
    let locked = s.pdm_locked_branches(item);
    assert_eq!(locked[0].0, b);
    assert_eq!(
        locked.iter().map(|(_, n, _)| *n).collect::<Vec<_>>(),
        vec![Some(2), Some(2)]
    );
}

#[test]
fn a_branch_nothing_was_started_from_deletes_and_its_document_goes_back() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    let a = link(&s).branch().unwrap();
    wait(&mut s, "v1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let v1 = s.pdm.details[&item].versions[0].id;
    // a branch started from v1, nothing committed on it
    let start = |s: &mut AppState, name: &str| {
        run(
            s,
            "pdm.open_version",
            json!({ "item": item, "version": v1 }),
        )
        .unwrap();
        // v1 is the first branch's newest: that branch, in its tab
        wait(s, "v1 open", |s| {
            s.pdm_active_link().is_some_and(|l| l.version == v1)
        });
        let doc = s.active().unwrap().id;
        // New Branch, Start Editing's choice: Lock on a version at the head
        // of a branch open in a tab takes that branch there and shows it, which here is the first branch, once b is gone
        // (Lock then Branch failed from 3zim.65's own commit: never run)
        run(s, "pdm.branch", json!({ "doc": doc.0, "name": name })).unwrap();
        wait(s, "the branch", |s| {
            matches!(s.pdm_access(doc), Access::Editing { .. })
                && s.pdm.details[&item]
                    .item
                    .as_ref()
                    .is_some_and(|i| i.branches.len() == 2)
        });
        doc
    };
    let doc = start(&mut s, "b");
    // the first: b was started from it
    let e = run(
        &mut s,
        "pdm.delete_branch",
        json!({ "item": item, "branch": a }),
    )
    .unwrap_err();
    assert!(e.starts_with("b was started from "), "{e}");
    // b: asked, then gone; its document closes, v1 shows in its place
    run(&mut s, "pdm.delete_branch", json!({ "doc": doc.0 })).unwrap();
    assert!(matches!(
        s.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::DeleteBranch {
            versions: 0,
            work: false,
            ..
        })
    ));
    s.pdm_dialog_key("enter", "enter");
    wait(&mut s, "b deleted, v1 back", |s| {
        !s.documents.iter().any(|d| d.id == doc)
            && s.pdm.details[&item]
                .item
                .as_ref()
                .is_some_and(|i| i.branches.len() == 1)
            && s.pdm_active_link()
                .is_some_and(|l| l.version == v1 && !l.editing)
    });
    assert!(s.pdm.view.dialog.is_none());
    // work not committed: the question says it is lost, and it is
    let doc = start(&mut s, "c");
    change(&mut s);
    run(&mut s, "pdm.delete_branch", json!({ "doc": doc.0 })).unwrap();
    assert!(matches!(
        s.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::DeleteBranch { work: true, .. })
    ));
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "c deleted", |s| {
        !s.documents.iter().any(|d| d.id == doc)
            && s.pdm.details[&item]
                .item
                .as_ref()
                .is_some_and(|i| i.branches.len() == 1)
    });
}

#[test]
fn someone_elses_lock_is_offered_its_choices_and_asking_tells_them() {
    let Some(srv) = server() else { return };
    let mut ada = srv.app("ada@example.com", "ada");
    change(&mut ada);
    let item = add(&mut ada, &srv, "Shaft");
    srv.person("Chloe", Role::Editor);
    let mut chloe = srv.app("chloe@example.com", "chloe");
    run(&mut chloe, "pdm.open_version", json!({ "item": item })).unwrap();
    wait(&mut chloe, "the shaft open", |s| {
        s.pdm_active_link().is_some_and(|l| l.item == item)
    });
    // Ada's branch, followed: her last commit, read-only
    assert!(matches!(
        chloe.pdm_active_link().unwrap().line,
        Line::Branch(_)
    ));
    wait(&mut chloe, "its lock known", |s| {
        let d = s.active().unwrap().id;
        matches!(s.pdm_access(d), Access::Locked { .. })
    });
    let doc = chloe.active().unwrap().id;
    // a tool is refused with no pop-up; the lock itself
    // offers its choices
    assert!(run(&mut chloe, "sketch.new", Value::Null).is_err());
    assert!(chloe.pdm.view.popover.is_none());
    run(&mut chloe, "pdm.lock", json!({ "doc": doc.0 })).unwrap();
    let Some(crate::pdm_dialogs::Popover::OtherLock { branch, lock, .. }) =
        chloe.pdm.view.popover.clone()
    else {
        panic!("someone else's lock offers its choices");
    };
    assert_eq!(lock.user.name, "Ada Lovelace");
    run(
        &mut chloe,
        "pdm.ask_unlock",
        json!({ "branch": branch, "who": "Ada" }),
    )
    .unwrap();
    // Ada hears it, with its buttons
    wait(&mut ada, "the ask", |s| {
        s.toasts
            .iter()
            .any(|t| t.title.contains("asked you to unlock"))
    });
    // Ada unlocks; Chloe, who waited, is told
    let adoc = ada.active().unwrap().id;
    run(&mut ada, "pdm.unlock", json!({ "doc": adoc.0 })).unwrap();
    wait(&mut chloe, "the wait over", |s| {
        s.toasts.iter().any(|t| t.title.ends_with("was unlocked"))
    });
    let _ = doc;
}

/// Sets the org's approval at a level (Ada, an org admin).
fn approval(srv: &Server, level: Level, approvers: u32) {
    let s = pdm_client::Server::parse(&srv.url).unwrap();
    let mut l = Lifecycle::default();
    match level {
        Level::Production => {
            l.approval.production = Approval {
                needed: approvers > 0,
                approvers: approvers.max(1),
                by: pdm_protocol::Role::Approver,
            }
        }
        Level::Prototype => {
            l.approval.prototype = Approval {
                needed: approvers > 0,
                approvers: approvers.max(1),
                by: pdm_protocol::Role::Approver,
            }
        }
    }
    srv._rt
        .block_on(http::call::<pdm_protocol::methods::SetOrgSettings>(
            &s,
            &srv.ada.token,
            &l,
        ))
        .unwrap();
}

#[test]
fn a_release_is_planned_released_and_its_revision_shows() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let doc = s.active().unwrap().id;
    run(&mut s, "pdm.release", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    let Some(crate::pdm_dialogs::Dialog::Release(r)) = s.pdm.view.dialog.clone() else {
        panic!()
    };
    // a first release is a prototype: P1, no approval by default
    assert_eq!(r.level, Level::Prototype);
    let plan = r.plan.unwrap();
    assert_eq!(plan.lines.len(), 1);
    assert_eq!(plan.lines[0].becomes.as_deref(), Some("P1"));
    assert!(!plan.approval.needed);
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "release.message", "text": "For the test rig" }),
    )
    .unwrap();
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "P1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.revisions.iter().any(|r| r.label == "P1"))
    });
    assert!(s.pdm.view.dialog.is_none());
    // a release never changes: the branch standing on it is let go
    wait(&mut s, "the branch let go", |s| {
        matches!(s.pdm_access(doc), Access::Unlocked { .. })
    });
    // what This Part and the item page offer on it now: production
    let offer = |s: &AppState| {
        let d = &s.pdm.details[&item];
        let v = d.version(s.pdm_link(doc).unwrap().version).unwrap();
        crate::pdm_release::release_offer(&v.revisions)
    };
    assert_eq!(
        offer(&s),
        Some(("Release to Production…", Some(Level::Production)))
    );
    // at production next: A; then the level's switch replans
    run(
        &mut s,
        "pdm.release",
        json!({ "doc": doc.0, "level": "production" }),
    )
    .unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    let Some(crate::pdm_dialogs::Dialog::Release(r)) = s.pdm.view.dialog.clone() else {
        panic!()
    };
    assert_eq!(
        r.plan.as_ref().unwrap().lines[0].becomes.as_deref(),
        Some("A")
    );
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "A", |s| {
        s.pdm
            .summary(item)
            .and_then(|x| x.main.as_ref())
            .is_some_and(|m| m.label == "A")
    });
    // released at production: nothing more to release it as
    wait(&mut s, "A on its version", |s| offer(s).is_none());
}

#[test]
fn a_production_release_waits_for_its_approver_who_approves_or_rejects() {
    let Some(srv) = server() else { return };
    approval(&srv, Level::Production, 1);
    let mut ada = srv.app("ada@example.com", "ada");
    change(&mut ada);
    add(&mut ada, &srv, "Motor Mount");
    let doc = ada.active().unwrap().id;
    srv.person("Rebecca", Role::Approver);
    let mut rebecca = srv.app("rebecca@example.com", "rebecca");
    run(
        &mut ada,
        "pdm.release",
        json!({ "doc": doc.0, "level": "production" }),
    )
    .unwrap();
    wait(&mut ada, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    run(
        &mut ada,
        "pdm.edit",
        json!({ "key": "release.message", "text": "Ready for the first batch" }),
    )
    .unwrap();
    run(&mut ada, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut ada, "submitted", |s| s.pdm.view.dialog.is_none());
    // Rebecca hears of it and has it waiting for her review
    wait(&mut rebecca, "the review", |s| {
        s.pdm.reviews.waiting.len() == 1
    });
    let rel = rebecca.pdm.reviews.waiting[0].clone();
    assert_eq!(rel.message, "Ready for the first batch");
    run(
        &mut rebecca,
        "pdm.open_review",
        json!({ "release": rel.id }),
    )
    .unwrap();
    wait(&mut rebecca, "its version open", |s| {
        s.pdm_review_here().is_some()
    });
    assert_eq!(
        rebecca
            .pdm_review_label(rebecca.active().unwrap().id)
            .as_deref(),
        Some("Review · Motor Mount A")
    );
    // read-only: a review never changes what it reviews
    assert!(run(&mut rebecca, "sketch.new", Value::Null).is_err());
    // with no review open there is nothing to compare, and it says so
    let open = rebecca.pdm.view.review.take();
    assert!(run(&mut rebecca, "pdm.compare_previous", Value::Null).is_err());
    rebecca.pdm.view.review = open;
    run(&mut rebecca, "pdm.compare_previous", Value::Null).unwrap();
    run(&mut rebecca, "pdm.compare_previous", Value::Null).unwrap();
    // Reject asks why first
    run(&mut rebecca, "pdm.reject", json!({ "release": rel.id })).unwrap();
    assert!(matches!(
        rebecca.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::Reject { .. })
    ));
    run(&mut rebecca, "pdm.dismiss", json!({})).unwrap();
    run(&mut rebecca, "pdm.approve", json!({ "release": rel.id })).unwrap();
    wait(&mut rebecca, "approved", |s| {
        s.pdm.reviews.waiting.is_empty()
    });
    wait(&mut ada, "released", |s| {
        s.pdm
            .reviews
            .submitted
            .iter()
            .any(|r| r.state == ReleaseState::Released)
    });
}

/// A branch unlocked here stays unlocked where what the server said of it
/// before comes after: it was taken for work whose copy was lost, and locked
/// again.
#[test]
fn a_branch_let_go_is_not_locked_again_by_an_answer_from_before() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let part = s.active().unwrap().id;
    let branch = s.pdm_link(part).unwrap().branch().unwrap();
    wait(&mut s, "its lock known", |s| s.pdm_held_here(item, branch));
    let before = s.pdm.details.get(&item).and_then(|d| d.item.clone());
    assert!(before.is_some());
    run(&mut s, "pdm.unlock", json!({ "doc": part.0 })).unwrap();
    wait(&mut s, "unlocked", |s| {
        matches!(s.pdm_access(part), Access::Unlocked { .. }) && !s.pdm_held_here(item, branch)
    });
    s.pdm.details.get_mut(&item).unwrap().item = before;
    assert!(s.pdm_held_here(item, branch));
    s.pdm_reclaim(part);
    assert_ne!(s.pdm.docs.reclaiming.get(&branch), Some(&true));
}

/// Inserted from the PDM, a released part is pinned to its release; a
/// newer release shows on its mark and in its popover, and moving to it
/// points the component at that version, one undo step of the assembly.
#[test]
fn a_component_is_pinned_to_its_release_and_moves_to_a_newer_one() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let part = s.active().unwrap().id;
    let release = |s: &mut AppState, label: &str| {
        run(
            s,
            "pdm.release",
            json!({ "doc": part.0, "level": "production" }),
        )
        .unwrap();
        wait(s, "the plan", |s| {
            matches!(&s.pdm.view.dialog,
                Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
        });
        run(s, "pdm.dialog", json!({ "what": "go" })).unwrap();
        let label = label.to_owned();
        wait(s, "the release", |s| {
            s.pdm
                .summary(item)
                .and_then(|x| x.main.as_ref())
                .is_some_and(|m| m.label == label)
        });
        // its branch was let go: locked again to carry on
        wait(s, "let go", |s| {
            matches!(s.pdm_access(part), Access::Unlocked { .. })
        });
        run(s, "pdm.lock", json!({ "doc": part.0 })).unwrap();
        wait(s, "locked again", |s| {
            matches!(s.pdm_access(part), Access::Editing { .. })
        });
    };
    release(&mut s, "A");
    let v1 = s.pdm.summary(item).unwrap().main.clone().unwrap().version;

    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    wait(&mut s, "the assembly", |s| {
        s.active().is_some_and(|d| d.state.assembly.is_some())
    });
    let asm = s.active().unwrap().id;
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "the component", |s| {
        s.doc(asm)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 1)
    });
    let comp = |s: &AppState| {
        let d = s.doc(asm).unwrap();
        crate::pdm_refs::components(s, d)
            .into_iter()
            .next()
            .expect("a PDM component")
    };
    let c = comp(&s);
    assert_eq!(c.link.item, item);
    assert_eq!(
        (c.link.line, c.link.version),
        (Line::Version, v1),
        "pinned to A"
    );
    assert_eq!(
        s.doc(asm)
            .unwrap()
            .state
            .assembly
            .as_ref()
            .unwrap()
            .components[0]
            .label,
        "Bearing Cap",
        "named by its title, not its file"
    );
    assert!(crate::pdm_refs::newer_release(&s, &c).is_none());

    // B released from the part's tab
    let i = s.documents.iter().position(|d| d.id == part).unwrap();
    s.show_part(i);
    change(&mut s);
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": part.0, "message": "Thread instead of a press fit", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&part)
    });
    release(&mut s, "B");
    let v2 = s.pdm.summary(item).unwrap().main.clone().unwrap().version;

    // the assembly's component offers B
    let i = s.documents.iter().position(|d| d.id == asm).unwrap();
    s.show_part(i);
    let c = comp(&s);
    assert_eq!(
        crate::pdm_refs::newer_release(&s, &c).map(|m| m.label),
        Some("B".into())
    );
    let choices = crate::pdm_refs::choices(&s, asm, &c, "Pump Assembly");
    assert!(choices[0].current && choices[0].label.starts_with("Revision A"));
    assert!(choices[1].newer && choices[1].label.starts_with("Revision B"));
    assert!(choices.iter().any(|x| x.command == "pdm.reference_follow"));
    let names: Vec<String> = c.names.iter().map(|n| n.to_string()).collect();
    let undo_before = s.doc(asm).unwrap().state.undo.len();
    run(
        &mut s,
        "pdm.reference_move_to_release",
        json!({ "doc": asm.0, "item": item, "components": names }),
    )
    .unwrap();
    wait(&mut s, "B used", |s| {
        s.doc(asm)
            .map(|d| crate::pdm_refs::components(s, d))
            .and_then(|r| r.first().map(|c| c.link.version))
            == Some(v2)
    });
    let d = s.doc(asm).unwrap();
    assert_eq!(d.state.undo.len(), undo_before + 1, "one undo step");
    assert!(AppState::part_unsaved(d), "a change of the assembly's");
    assert!(crate::pdm_refs::newer_release(&s, &comp(&s)).is_none());

    // following main, then pinned again
    run(
        &mut s,
        "pdm.reference_follow",
        json!({ "doc": asm.0, "item": item, "components": names }),
    )
    .unwrap();
    wait(&mut s, "following main", |s| {
        s.doc(asm)
            .map(|d| crate::pdm_refs::components(s, d))
            .and_then(|r| r.first().map(|c| c.link.line))
            == Some(Line::Main)
    });
    run(
        &mut s,
        "pdm.reference_pin",
        json!({ "doc": asm.0, "item": item, "components": names }),
    )
    .unwrap();
    wait(&mut s, "pinned to B", |s| {
        s.doc(asm)
            .map(|d| crate::pdm_refs::components(s, d))
            .and_then(|r| r.first().map(|c| (c.link.line, c.link.version)))
            == Some((Line::Version, v2))
    });

    // following main and saved, it shows C when C is released
    run(
        &mut s,
        "pdm.reference_follow",
        json!({ "doc": asm.0, "item": item, "components": names }),
    )
    .unwrap();
    wait(&mut s, "following main", |s| {
        s.doc(asm)
            .map(|d| crate::pdm_refs::components(s, d))
            .and_then(|r| r.first().map(|c| c.link.line))
            == Some(Line::Main)
    });
    let file = srv.dir.join("Pump Assembly.vola");
    run(
        &mut s,
        "file.save_as",
        json!({ "path": file.display().to_string() }),
    )
    .unwrap();
    wait(&mut s, "saved", |s| {
        s.doc(asm)
            .is_some_and(|d| !AppState::part_unsaved(d) && d.state.path.is_some())
    });
    let assembly = |s: &AppState| {
        s.documents
            .iter()
            .find(|d| d.state.assembly.is_some())
            .map(|d| d.id)
            .unwrap()
    };
    let next = |s: &mut AppState, label: &str, message: &str| {
        let i = s.documents.iter().position(|d| d.id == part).unwrap();
        s.show_part(i);
        change(s);
        let n = s.pdm.details[&item].versions.len();
        run(
            s,
            "pdm.commit",
            json!({ "doc": part.0, "message": message, "keep_lock": true }),
        )
        .unwrap();
        wait(s, "the commit", |s| {
            s.pdm
                .details
                .get(&item)
                .is_some_and(|d| d.versions.len() == n + 1)
                && !s.pdm.docs.committing.contains(&part)
        });
        release(s, label);
        s.pdm.summary(item).unwrap().main.clone().unwrap().version
    };
    let v3 = next(&mut s, "C", "A finer thread");
    // reopened from its file (a new document), the new C in it
    wait(&mut s, "the assembly showing C", |s| {
        let a = assembly(s);
        a != asm
            && s.doc(a)
                .map(|d| crate::pdm_refs::components(s, d))
                .and_then(|r| r.first().map(|c| c.link.version))
                == Some(v3)
    });
    let a = assembly(&s);
    assert!(
        !AppState::part_unsaved(s.doc(a).unwrap()),
        "showing it changes nothing"
    );

    // with unsaved changes it says so, and offers to stay
    let i = s.documents.iter().position(|d| d.id == a).unwrap();
    s.show_part(i);
    run(&mut s, "selection.set", json!({ "object": names[0] })).unwrap();
    run(&mut s, "assembly.float", Value::Null).unwrap();
    wait(&mut s, "floated", |s| {
        s.doc(a).is_some_and(AppState::part_unsaved)
    });
    let v4 = next(&mut s, "D", "A shorter boss");
    wait(&mut s, "the notice", |s| {
        s.toasts
            .iter()
            .any(|t| t.title == "Bearing Cap moved to v4")
    });
    let t = s
        .toasts
        .iter()
        .find(|t| t.title == "Bearing Cap moved to v4")
        .unwrap();
    let pin = t
        .actions
        .iter()
        .find(|x| x.0 == "Pin")
        .expect("Pin offered");
    assert_eq!(
        pin.2["version"],
        json!(v3),
        "Pin keeps the version it showed"
    );
    // the engine keeps the part loaded for it: nothing reopens yet
    assert_eq!(assembly(&s), a, "not reopened while it has unsaved changes");
    assert!(!s.pdm.docs.moved_waiting.is_empty());
    // saved, it and what shows the part follow
    run(&mut s, "file.save", json!({ "doc": a.0 })).unwrap();
    wait(&mut s, "the assembly showing D", |s| {
        let b = assembly(s);
        b != a
            && s.doc(b)
                .map(|d| crate::pdm_refs::components(s, d))
                .and_then(|r| r.first().map(|c| c.link.version))
                == Some(v4)
    });
    assert!(s.pdm.docs.moved_waiting.is_empty());
}

/// A sub-assembly goes in from the PDM as a part does, what is in it with it; a
/// drawing does not.
#[test]
fn a_sub_assembly_goes_in_from_pdm() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let part = add(&mut s, &srv, "Bearing Cap");
    let new_assembly = |s: &mut AppState| {
        run(s, "file.new_assembly", Value::Null).unwrap();
        wait(s, "the assembly", |s| {
            s.active().is_some_and(|d| d.state.assembly.is_some())
        });
        s.active().unwrap().id
    };
    let inner = new_assembly(&mut s);
    run(&mut s, "pdm.insert", json!({ "item": part })).unwrap();
    wait(&mut s, "its part", |s| {
        s.doc(inner)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 1)
    });
    let set = add(&mut s, &srv, "Bearing Set");

    let top = new_assembly(&mut s);
    run(&mut s, "pdm.insert", json!({ "item": set })).unwrap();
    wait(&mut s, "the sub-assembly", |s| {
        s.doc(top)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 1)
    });
    let c = &s
        .doc(top)
        .unwrap()
        .state
        .assembly
        .as_ref()
        .unwrap()
        .components[0];
    let labels: Vec<&str> = c
        .sub
        .as_deref()
        .expect("a sub-assembly")
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, ["Bearing Cap"]);
}

/// The organisation's tab: a member's role set across their projects, someone
/// invited with a password shown once, a project overriding a card and taking it
/// back, the organisation's scheme changed, a new project. What shows in an
/// assembly is no change to commit. Its Hide is an undo step and saved with the
/// file so it reopens as it was left, and the PDM sees nothing to commit, then or
/// on reopening; a real change after it does. On a version it cannot save, it asks
/// nothing, and Undo takes it back without a lock.
#[test]
fn what_shows_in_an_assembly_is_nothing_to_commit() {
    let Some(srv) = server() else { return };
    // as on the app's engine: no document moves between engines
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    wait(&mut s, "the assembly", |s| {
        s.active().is_some_and(|d| d.state.assembly.is_some())
    });
    let asm = s.active().unwrap().id;
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "the component", |s| {
        s.doc(asm)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 1)
    });
    let name = s
        .doc(asm)
        .unwrap()
        .state
        .assembly
        .as_ref()
        .unwrap()
        .components[0]
        .name
        .to_string();
    add(&mut s, &srv, "Pump Assembly");
    let asm = s.active().unwrap().id;
    assert!(matches!(s.pdm_access(asm), Access::Editing { .. }));
    wait(&mut s, "Nothing to commit", |s| !s.pdm_has_changes(asm));
    let visible = |s: &AppState, asm| {
        s.doc(asm)
            .unwrap()
            .state
            .assembly
            .as_ref()
            .unwrap()
            .components[0]
            .visible
    };

    // hidden: a step, the tab says so, and nothing to commit
    run(
        &mut s,
        "assembly.toggle_visible",
        json!({ "component": name }),
    )
    .unwrap();
    wait(&mut s, "hidden", |s| !visible(s, asm));
    assert_eq!(
        s.doc(asm).unwrap().state.undo.first().map(String::as_str),
        Some("Hide")
    );
    assert!(s.has_unsaved_work(s.doc(asm).unwrap()), "the tab says so");
    assert!(!s.pdm_has_changes(asm));
    assert!(s.pdm_changes(asm).is_empty());
    assert_eq!(s.pdm_commit_state(asm).label(), "Nothing to Commit");

    // saved and opened again: as it was left, and still nothing to commit
    run(&mut s, "file.save", json!({ "doc": asm.0 })).unwrap();
    wait(&mut s, "saved", |s| {
        s.doc(asm).is_some_and(|d| !s.has_unsaved_work(d))
    });
    assert!(!s.pdm_has_changes(asm));
    let path = s.doc(asm).unwrap().state.path.clone().unwrap();
    run(&mut s, "file.close", json!({ "doc": asm.0, "force": true })).unwrap();
    s.settle();
    run(&mut s, "file.open", json!({ "path": path })).unwrap();
    wait(&mut s, "open again", |s| {
        s.active()
            .is_some_and(|d| d.state.path.as_ref() == Some(&path) && d.state.assembly.is_some())
    });
    let asm = s.active().unwrap().id;
    wait(&mut s, "its work asked", |s| {
        s.pdm.docs.saved_work.contains_key(&asm)
    });
    assert!(!visible(&s, asm), "hidden as it was left");
    assert!(
        !s.pdm_has_changes(asm),
        "the file differs from its version only by what shows"
    );

    // a real change is one, and listed without the Hide
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "a second component", |s| {
        s.doc(asm)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 2)
    });
    assert!(s.pdm_has_changes(asm));
    assert!(
        s.pdm_changes(asm)
            .iter()
            .all(|step| step != "Hide" && step != "Show"),
        "{:?}",
        s.pdm_changes(asm)
    );
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": asm.0, "message": "A second cap", "keep_lock": false }),
    )
    .unwrap();
    wait(&mut s, "committed and let go", |s| {
        matches!(s.pdm_access(asm), Access::Unlocked { .. })
    });

    // not locked: shown or hidden all the same, nothing to save, Undo free
    let shown = visible(&s, asm);
    run(
        &mut s,
        "assembly.toggle_visible",
        json!({ "component": name }),
    )
    .unwrap();
    wait(&mut s, "changed", |s| visible(s, asm) != shown);
    assert!(
        !s.has_unsaved_work(s.doc(asm).unwrap()),
        "its file cannot take it: nothing asked"
    );
    run(&mut s, "edit.undo", Value::Null).unwrap();
    wait(&mut s, "undone", |s| visible(s, asm) == shown);
}

#[test]
fn an_admin_sets_roles_invites_and_a_project_overrides_a_card() {
    use crate::pdm_admin::{AdminDialog, org_role, overrides_count};
    let Some(srv) = server() else { return };
    let _bea = srv.person("Bea", Role::Editor);
    let mut s = srv.app("ada@example.com", "ada");
    run(&mut s, "pdm.org_settings", json!({})).unwrap();
    wait(&mut s, "the members", |s| {
        s.pdm
            .admin
            .members
            .as_ref()
            .is_some_and(|m| m.iter().any(|x| x.user.name == "Bea"))
    });
    let role_of = |s: &AppState, name: &str| {
        s.pdm
            .admin
            .members
            .iter()
            .flatten()
            .find(|x| x.user.name == name)
            .and_then(org_role)
    };
    assert_eq!(role_of(&s, "Bea"), Some(Role::Editor));
    run(
        &mut s,
        "pdm.set_role",
        json!({ "user": "Bea", "role": "approver" }),
    )
    .unwrap();
    wait(&mut s, "Bea an approver", |s| {
        role_of(s, "Bea") == Some(Role::Approver)
    });

    run(
        &mut s,
        "pdm.invite",
        json!({ "name": "Fay", "email": "fay@example.com", "role": "viewer", "projects": "all" }),
    )
    .unwrap();
    wait(&mut s, "Fay invited", |s| {
        matches!(
            &s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                made: Some(_),
                ..
            }))
        ) && role_of(s, "Fay") == Some(Role::Viewer)
    });
    let fay = s
        .pdm
        .admin
        .members
        .iter()
        .flatten()
        .find(|x| x.user.name == "Fay")
        .cloned()
        .unwrap();
    assert!(fay.last_seen.is_none(), "never signed in");
    assert_eq!(fay.projects.len(), 1);
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    assert!(s.pdm.view.dialog.is_none());

    // Pump Line: a production release needs two approvers, then not
    run(
        &mut s,
        "pdm.project_settings",
        json!({ "project": "Pump Line" }),
    )
    .unwrap();
    let project = srv.project;
    wait(&mut s, "its settings", |s| {
        s.pdm.admin.projects.contains_key(&project)
    });
    let count = |s: &AppState| {
        s.pdm.admin.projects[&project]
            .overrides
            .as_ref()
            .map(overrides_count)
            .unwrap_or(0)
    };
    assert_eq!(count(&s), 0);
    run(
        &mut s,
        "pdm.set_level",
        json!({ "level": "production", "what": "needed", "value": true }),
    )
    .unwrap();
    wait(&mut s, "overridden", |s| count(s) == 1);
    run(
        &mut s,
        "pdm.set_level",
        json!({ "level": "production", "what": "approvers", "value": 2 }),
    )
    .unwrap();
    wait(&mut s, "two approvers", |s| {
        s.pdm.admin.projects[&project]
            .effective
            .approval
            .production
            .approvers
            == 2
    });
    let said = crate::pdm_admin::overrides_said(
        "Pump Line",
        s.pdm.admin.projects[&project].overrides.as_ref().unwrap(),
    );
    assert!(said.contains("needs two approvers"), "{said}");
    assert!(
        !s.pdm
            .admin
            .org
            .as_ref()
            .unwrap()
            .org
            .approval
            .production
            .needed,
        "the organisation's unchanged"
    );
    run(
        &mut s,
        "pdm.reset_override",
        json!({ "level": "production", "what": "approval" }),
    )
    .unwrap();
    wait(&mut s, "reset", |s| count(s) == 0);

    // the organisation's prototype prefix, typed in its card
    run(
        &mut s,
        "pdm.ui",
        json!({ "what": "admin_page", "page": "approval" }),
    )
    .unwrap();
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "admin.level.prototype.prefix", "text": "Q", "done": true }),
    )
    .unwrap();
    wait(&mut s, "Q1", |s| {
        s.pdm
            .admin
            .org
            .as_ref()
            .is_some_and(|v| v.org.schemes.prototype.part.prefix == "Q")
    });

    run(&mut s, "pdm.new_project", json!({ "name": "Test Rig" })).unwrap();
    wait(&mut s, "Test Rig", |s| {
        s.pdm.projects.iter().any(|p| p.name == "Test Rig")
            && matches!(s.pdm.admin.page, crate::pdm_admin::AdminPage::Project(_))
    });
}

/// A final release's outputs, made where it was submitted: the queue lists
/// them (a STEP, a thumbnail and the large picture); quitting asks first;
/// the maker writes the STEP into the store beside the version and says it
/// is done; a part with nothing to draw fails its pictures, saying so, and
/// Retry tries again.
#[test]
fn a_release_s_outputs_are_made_here_and_uploaded() {
    use pdm_protocol::{OutputKind, OutputState};
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let part = s.active().unwrap().id;
    run(&mut s, "pdm.release", json!({ "doc": part.0 })).unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "its outputs", |s| s.pdm.queue.outputs.len() == 3);
    let q = &s.pdm.queue;
    assert!(
        q.outputs
            .iter()
            .all(|o| o.state == OutputState::Pending && o.item == item)
    );
    assert_eq!(q.counts(), (0, 3));
    assert!(s.pdm_outputs_waiting());
    // quitting now asks first
    run(&mut s, "file.quit", Value::Null).unwrap();
    assert!(matches!(
        s.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::Outputs)
    ));
    assert!(!s.files.quit_now);
    run(&mut s, "pdm.dismiss", Value::Null).unwrap();

    // the helper's work, beside the app and on its cache, which the app
    // holds
    let mut h = srv.helper(&s, "ada");
    let done = |s: &AppState, k: OutputKind| {
        s.pdm
            .queue
            .outputs
            .iter()
            .find(|o| o.kind == k)
            .map(|o| o.state)
    };
    let made = |s: &AppState| {
        done(s, OutputKind::Step) == Some(OutputState::Done)
            && [OutputKind::Thumbnail, OutputKind::Picture]
                .into_iter()
                .all(|k| matches!(done(s, k), Some(OutputState::Done | OutputState::Failed)))
    };
    wait(&mut h, "the helper's STEP made", made);
    // the app, still holding the cache, hears it done
    run(&mut s, "pdm.queue", json!({})).unwrap();
    wait(&mut s, "the STEP made", made);
    let step = s
        .pdm
        .queue
        .outputs
        .iter()
        .find(|o| o.kind == OutputKind::Step)
        .cloned()
        .unwrap();
    let file = step.file.clone().unwrap();
    assert_eq!(file.name, "Bearing Cap P1.step");
    let in_store = srv
        .store
        .join(item.0.to_string())
        .join(step.version.0.to_string())
        .join(&file.name);
    assert!(in_store.is_file(), "beside the version in the store");
    assert!(
        step.made_by
            .as_ref()
            .is_some_and(|u| u.name == "Ada Lovelace")
    );
    let thumb = s
        .pdm
        .queue
        .outputs
        .iter()
        .find(|o| o.kind == OutputKind::Thumbnail)
        .cloned()
        .unwrap();
    // the mock builds no solids: nothing to draw
    assert_eq!(thumb.state, OutputState::Failed);
    assert!(
        thumb
            .error
            .as_deref()
            .is_some_and(|e| e.contains("no bodies to draw")),
        "{:?}",
        thumb.error
    );
    // saved out of the store
    let out = srv.dir.join("saved.step");
    run(
        &mut s,
        "pdm.save_output",
        json!({ "output": step.id, "path": out.display().to_string() }),
    )
    .unwrap();
    wait(&mut s, "saved", |_| out.is_file());
    // retried: made again by a helper started for it (the one before
    // finished), and fails again for the same reason
    drop(h);
    run(&mut s, "pdm.retry_output", json!({ "output": thumb.id })).unwrap();
    let mut h = srv.helper(&s, "ada");
    let retried = |s: &AppState| {
        s.pdm.queue.outputs.iter().any(|o| {
            o.id == thumb.id && o.state == OutputState::Failed && o.updated_at > thumb.updated_at
        })
    };
    wait(&mut h, "retried by the helper", retried);
    wait(&mut s, "retried", retried);
}

/// A release of a part with configurations: it is baking first, a geometry to
/// bake for each configuration and nothing else to make; the helper bakes
/// them beside the version in the store; then the release is made, and a STEP
/// of each configuration follows, named by it.
#[test]
fn a_release_bakes_every_configuration_before_it_is_made() {
    use pdm_protocol::{OutputKind, OutputState, ReleaseState};
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    run(&mut s, "configuration.new", Value::Null).unwrap();
    for ch in "Long".chars() {
        assert!(s.text_input(&ch.to_string(), Some(ch), false), "{ch}");
    }
    assert!(s.text_input("enter", None, false));
    wait(&mut s, "two configurations", |s| {
        s.active().is_some_and(|d| d.configurations().len() == 2)
    });
    let ids: Vec<u64> = s
        .active()
        .unwrap()
        .configurations()
        .iter()
        .map(|c| c.id.0)
        .collect();
    // each its own number, or the Add is refused
    for (id, n) in ids.iter().zip(["PL-HINGE-PLATE", "PL-HINGE-PLATE-LONG"]) {
        run(
            &mut s,
            "configuration.set_property",
            json!({ "id": id, "property": "part_number", "value": n }),
        )
        .unwrap();
    }
    let item = add(&mut s, &srv, "Hinge Plate");
    let part = s.active().unwrap().id;
    run(&mut s, "pdm.release", json!({ "doc": part.0 })).unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "its geometry to bake", |s| {
        s.pdm.queue.outputs.len() == 2
    });
    let q = &s.pdm.queue;
    assert!(q.outputs.iter().all(|o| {
        o.kind == OutputKind::Geometry && o.state == OutputState::Pending && o.item == item
    }));
    assert_eq!(
        q.outputs
            .iter()
            .filter_map(|o| o.configuration.as_ref().map(|c| c.name.clone()))
            .collect::<std::collections::BTreeSet<_>>(),
        ["Default", "Long"].map(str::to_owned).into()
    );
    // not released yet: no revision
    assert!(
        q.releases.values().any(|r| r.state == ReleaseState::Baking),
        "{:?}",
        q.releases.values().map(|r| r.state).collect::<Vec<_>>()
    );

    let mut h = srv.helper(&s, "ada");
    let count = |s: &AppState, kind: OutputKind, state: OutputState| {
        s.pdm
            .queue
            .outputs
            .iter()
            .filter(|o| o.kind == kind && o.state == state)
            .count()
    };
    // baked: the release is made, and each configuration's STEP follows
    wait(&mut h, "every configuration baked", |s| {
        count(s, OutputKind::Geometry, OutputState::Done) == 2
    });
    wait(&mut h, "a STEP of each configuration", |s| {
        count(s, OutputKind::Step, OutputState::Done) == 2
    });
    run(&mut s, "pdm.queue", json!({})).unwrap();
    wait(&mut s, "the app hears them", |s| {
        count(s, OutputKind::Step, OutputState::Done) == 2
    });
    let outs = s.pdm.queue.outputs.clone();
    let version = outs[0].version;
    let folder = srv
        .store
        .join(item.0.to_string())
        .join(version.0.to_string());
    for id in &ids {
        assert!(
            folder.join(pdm_protocol::baked_name(*id)).is_file(),
            "configuration {id} baked beside the version"
        );
    }
    let steps: std::collections::BTreeSet<String> = outs
        .iter()
        .filter(|o| o.kind == OutputKind::Step)
        .filter_map(|o| o.file.as_ref().map(|f| f.name.clone()))
        .collect();
    assert_eq!(
        steps,
        ["Hinge Plate P1 Default.step", "Hinge Plate P1 Long.step"]
            .map(str::to_owned)
            .into()
    );
    wait(&mut s, "released", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| !d.revisions.is_empty())
    });
}

/// Copy as New Item: the version's file copied to the user's folder and
/// opened as "Copy of …", its Add dialog open; added, the new item says
/// what it was copied from.
#[test]
fn a_version_is_copied_as_a_new_item() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    wait(&mut s, "v1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let v1 = s.pdm.details[&item].versions[0].id;
    let docs = s.documents.len();
    run(
        &mut s,
        "pdm.copy_as_new",
        json!({ "item": item, "version": v1 }),
    )
    .unwrap();
    wait(&mut s, "the copy", |s| {
        s.documents.len() == docs + 1
            && s.active()
                .is_some_and(|d| d.state.label == "Copy of Bracket")
            && matches!(
                &s.pdm.view.dialog,
                Some(crate::pdm_dialogs::Dialog::Commit(_))
            )
    });
    let copy = s.active().unwrap().id;
    assert_eq!(
        s.pdm_access(copy),
        Access::Local,
        concat!("not in ", pdm!(), " yet")
    );
    run(
        &mut s,
        "pdm.add",
        json!({
            "doc": copy.0,
            "project": srv.project,
            "title": "Bracket, long",
            // its own: the copy starts with none
            "part_number": "PL-BRACKET-LONG",
            "message": "From the bracket",
            "keep_lock": false,
        }),
    )
    .unwrap();
    wait(&mut s, "added", |s| {
        s.pdm_link(copy).is_some() && !s.pdm.docs.committing.contains(&copy)
    });
    let new_item = s.pdm_link(copy).unwrap().item;
    assert_ne!(new_item, item);
    wait(&mut s, "its version", |s| {
        s.pdm
            .details
            .get(&new_item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    assert_eq!(s.pdm.details[&new_item].versions[0].copied_from, Some(v1));
}

/// Make Obsolete asks why first (it is never undone); answered, the
/// revision is obsolete.
#[test]
fn a_revision_is_made_obsolete_saying_why() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Spacer");
    let doc = s.active().unwrap().id;
    run(&mut s, "pdm.release", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "P1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.revisions.iter().any(|r| r.label == "P1"))
    });
    run(
        &mut s,
        "pdm.make_obsolete",
        json!({ "item": item, "revision": "P1", "level": "prototype" }),
    )
    .unwrap();
    assert!(matches!(
        s.pdm.view.dialog,
        Some(crate::pdm_dialogs::Dialog::Obsolete { .. })
    ));
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "obsolete.reason", "text": "Wrong material" }),
    )
    .unwrap();
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "obsolete", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.revisions.iter().any(|r| r.label == "P1" && r.obsolete))
    });
}

/// A drawing is an item as a part is: added to the PDM with what it shows
/// referenced, committed as it changes, opened read-only on another
/// computer with its part found beside it in that cache; its model's
/// version switched from the Models tab.
#[test]
fn a_drawing_is_an_item_and_finds_its_part_in_any_cache() {
    use crate::pdm_docs::drawing_doc;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let part_item = add(&mut s, &srv, "Bracket");
    run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
    run(
        &mut s,
        "drawing.new_dialog",
        json!({ "views": "standard3" }),
    )
    .unwrap();
    run(&mut s, "drawing.create", Value::Null).unwrap();
    let drawing = s.drawing().unwrap().id;
    let doc = drawing_doc(drawing);
    assert_eq!(s.pdm_access(doc), Access::Local);
    run(
        &mut s,
        "pdm.add",
        json!({
            "doc": doc.0,
            "project": srv.project,
            "title": "Bracket General Arrangement",
            "part_number": "PL-1001-D",
            "message": "Three views",
            "keep_lock": true,
        }),
    )
    .unwrap();
    wait(&mut s, "the drawing added", |s| {
        s.pdm_link(doc).is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    let item = s.pdm_link(doc).unwrap().item;
    assert_eq!(
        s.drawing().unwrap().drawing.name,
        "Bracket General Arrangement",
        "named by its title, not as it was made"
    );
    let path = s.drawing().unwrap().path.clone().unwrap();
    assert!(path.ends_with("item.vola") && s.pdm_in_cache(&path));
    wait(&mut s, "its version", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let v1 = s.pdm.details[&item].versions[0].clone();
    assert_eq!(s.pdm.summary(item).map(|x| x.kind), Some(ItemKind::Drawing));
    assert!(
        v1.manifest
            .references
            .iter()
            .any(|r| r.item == part_item && r.kind == RefKind::Model),
        "what it shows, referenced: {:?}",
        v1.manifest.references
    );
    // a change of the drawing's, committed
    run(&mut s, "sheet.add", Value::Null).unwrap();
    assert!(s.pdm_has_changes(doc));
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "A second sheet", "keep_lock": false }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&doc)
    });
    assert!(matches!(s.pdm_access(doc), Access::Unlocked { .. }));
    // read-only now: its tools are refused
    assert!(run(&mut s, "sheet.add", Value::Null).is_err());

    // another computer: the drawing opens, its part found in that cache
    let mut b = srv.app("ada@example.com", "ada-desktop");
    // no release yet: its branch's head
    run(&mut b, "pdm.open_version", json!({ "item": item })).unwrap();
    wait(&mut b, "the drawing open", |b| !b.drawings.is_empty());
    wait(&mut b, "its part found", |b| {
        b.drawings[0].models.values().all(|m| !m.missing) && !b.documents.is_empty()
    });
    let e = &b.drawings[0];
    assert_eq!(e.drawing.name, "Bracket General Arrangement");
    // its part number kept in its file, read back there
    let bdoc = drawing_doc(e.id);
    assert_eq!(
        b.pdm.docs.props.get(&bdoc).map(|p| p.part_number.as_str()),
        Some("PL-1001-D")
    );
    let e = &b.drawings[0];
    assert_eq!(e.drawing.sheets.len(), 2, "v2, with its second sheet");
    let model_doc = e.models.values().next().unwrap().doc;
    let part_path = b.doc(model_doc).unwrap().state.path.clone().unwrap();
    assert!(
        b.pdm_in_cache(&part_path),
        "the part from this computer's cache"
    );
}

/// A drawing released with its part: its PDF, its DXF and its sheet's
/// thumbnail and large picture made here and uploaded, from the
/// drawing laid out as the release froze it.
#[test]
fn a_released_drawing_hands_on_its_pdf_and_thumbnail() {
    use crate::pdm_docs::drawing_doc;
    use pdm_protocol::{OutputKind, OutputState};
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let _part = add(&mut s, &srv, "Bracket");
    run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
    run(
        &mut s,
        "drawing.new_dialog",
        json!({ "views": "standard3" }),
    )
    .unwrap();
    run(&mut s, "drawing.create", Value::Null).unwrap();
    let doc = drawing_doc(s.drawing().unwrap().id);
    run(
        &mut s,
        "pdm.add",
        json!({ "doc": doc.0, "project": srv.project, "title": "Bracket Drawing", "part_number": "PL-1001-D",
                "message": "Three views", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "the drawing added", |s| {
        s.pdm_link(doc).is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    let item = s.pdm_link(doc).unwrap().item;
    wait(&mut s, "its details", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    run(&mut s, "pdm.release", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    let Some(crate::pdm_dialogs::Dialog::Release(r)) = s.pdm.view.dialog.clone() else {
        panic!()
    };
    assert_eq!(
        r.plan.as_ref().unwrap().lines.len(),
        2,
        "the drawing and its part"
    );
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "seven outputs", |s| s.pdm.queue.outputs.len() == 7);
    s.pdm_become_maker();
    let state_of = |s: &AppState, k: OutputKind| {
        s.pdm
            .queue
            .outputs
            .iter()
            .find(|o| o.item == item && o.kind == k)
            .map(|o| o.state)
    };
    wait(&mut s, "the drawing's outputs made", |s| {
        [
            OutputKind::Pdf,
            OutputKind::Dxf,
            OutputKind::Thumbnail,
            OutputKind::Picture,
        ]
        .into_iter()
        .all(|k| state_of(s, k) == Some(OutputState::Done))
    });
    let pdf = s
        .pdm
        .queue
        .outputs
        .iter()
        .find(|o| o.item == item && o.kind == OutputKind::Pdf)
        .cloned()
        .unwrap();
    assert_eq!(pdf.file.as_ref().unwrap().name, "Bracket Drawing P1.pdf");
    let in_store = srv
        .store
        .join(item.0.to_string())
        .join(pdf.version.0.to_string())
        .join("Bracket Drawing P1.pdf");
    let bytes = std::fs::read(&in_store).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "a PDF");
    // its DXF beside it, made with it from the one open
    let dxf = s
        .pdm
        .queue
        .outputs
        .iter()
        .find(|o| o.item == item && o.kind == OutputKind::Dxf)
        .cloned()
        .unwrap();
    assert_eq!(dxf.file.as_ref().unwrap().name, "Bracket Drawing P1.dxf");
    let dxf = std::fs::read_to_string(in_store.with_file_name("Bracket Drawing P1.dxf")).unwrap();
    assert!(
        dxf.contains("SECTION") && dxf.trim_end().ends_with("EOF"),
        "a DXF"
    );
    // the pictures named by the revision, each its own size
    for (k, name, px) in [
        (
            OutputKind::Thumbnail,
            "Bracket Drawing P1 thumbnail.png",
            256u32,
        ),
        (OutputKind::Picture, "Bracket Drawing P1.png", 1024),
    ] {
        let o = s
            .pdm
            .queue
            .outputs
            .iter()
            .find(|o| o.item == item && o.kind == k)
            .cloned()
            .unwrap();
        assert_eq!(o.file.as_ref().unwrap().name, name);
        let png = std::fs::read(in_store.with_file_name(name)).unwrap();
        // a PNG's width, big-endian after its signature and IHDR's header
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        assert_eq!(width, px, "{name}");
    }
    // Save All: every file of it, in a folder for the item, by its part
    // number, and one for its revision (a test's under the temporary
    // folder)
    let folder = std::env::temp_dir()
        .join("cad-outputs")
        .join("PL-1001-D")
        .join("P1");
    let _ = std::fs::remove_dir_all(&folder);
    run(
        &mut s,
        "pdm.save_output",
        json!({ "item": item, "version": pdf.version }),
    )
    .unwrap();
    let names = [
        "Bracket Drawing P1.pdf",
        "Bracket Drawing P1.dxf",
        "Bracket Drawing P1 thumbnail.png",
        "Bracket Drawing P1.png",
    ];
    wait(&mut s, "all saved", |_| {
        names.iter().all(|n| folder.join(n).is_file())
    });
    // again: the same files there already, nothing doubled
    run(
        &mut s,
        "pdm.save_output",
        json!({ "item": item, "version": pdf.version }),
    )
    .unwrap();
    s.settle();
    wait(&mut s, "saved again", |s| s.toasts.len() >= 2);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);
}

/// A part is weighed for its manifest: its solids
/// by their materials' densities, the item page's Mass.
#[test]
fn a_part_is_weighed_for_its_manifest() {
    use crate::app_state::{KernelReply, block};
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    // the mock's part with a body, a 10 mm cube, in the test's own folder
    // (adding saves it where it is)
    let path = srv.dir.join("cube.vola");
    s.worker.submit(move |k| {
        let info = block(k.doc_open(&path)).unwrap();
        KernelReply::ShowcaseBuilt {
            tree: block(k.doc_tree(info.id)).unwrap(),
            problem: None,
        }
    });
    s.settle();
    run(
        &mut s,
        "look.apply",
        json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
    )
    .unwrap();
    let item = add(&mut s, &srv, "Cube");
    wait(&mut s, "v1", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let kg = s.pdm.details[&item].versions[0].manifest.mass_kg;
    // a litre's thousandth of steel at 7850 kg/m³
    assert!(kg.is_some_and(|kg| (kg - 0.00785).abs() < 1e-9), "{kg:?}");
    // a part with nothing to weigh says no mass
    run(&mut s, "file.new", Value::Null).unwrap();
    change(&mut s);
    let blank = add(&mut s, &srv, "Blank");
    wait(&mut s, "its v1", |s| {
        s.pdm
            .details
            .get(&blank)
            .is_some_and(|d| d.versions.len() == 1)
    });
    assert_eq!(s.pdm.details[&blank].versions[0].manifest.mass_kg, None);
}

/// A document closed leaves nothing of it in the PDM's state, so a
/// document that later gets its id (a new kernel numbers from 1 again)
/// is never taken for it; a file of its own opened under that id is no
/// item.
#[test]
fn a_closed_document_leaves_no_link_behind() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    assert!(s.pdm.docs.links.contains_key(&doc));
    run(&mut s, "file.close", json!({ "doc": doc.0, "force": true })).unwrap();
    assert!(!s.pdm.docs.links.contains_key(&doc));
    assert!(!s.pdm.docs.undo_base.contains_key(&doc));
    // a stale entry under an id nobody has is dropped when ids change
    s.pdm
        .docs
        .links
        .insert(cad_core::ids::DocId(4242), link_stub());
    s.pdm.docs.retain(&|d| d != cad_core::ids::DocId(4242));
    assert!(!s.pdm.docs.links.contains_key(&cad_core::ids::DocId(4242)));
}

fn link_stub() -> crate::pdm_docs::DocLink {
    crate::pdm_docs::DocLink {
        item: ItemId(uuid::Uuid::nil()),
        version: VersionId(uuid::Uuid::nil()),
        line: Line::Main,
        editing: false,
    }
}

/// A Release dialog takes only its own plan: Release on one item,
/// dismissed, then Release on another at the same level, shows the
/// second one's, whichever answer comes last.
#[test]
fn a_release_dialog_takes_only_its_own_plan() {
    use crate::pdm_dialogs::Dialog;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let a = add(&mut s, &srv, "Pump Housing");
    let doc_a = s.active().unwrap().id;
    run(&mut s, "file.new", Value::Null).unwrap();
    change(&mut s);
    let b = add(&mut s, &srv, "Impeller");
    let doc_b = s.active().unwrap().id;
    for _ in 0..3 {
        let ia = s.documents.iter().position(|d| d.id == doc_a).unwrap();
        s.show_part(ia);
        s.run("pdm.release", json!({ "level": "production" }));
        s.run("pdm.dismiss", Value::Null);
        let ib = s.documents.iter().position(|d| d.id == doc_b).unwrap();
        s.show_part(ib);
        s.run("pdm.release", json!({ "level": "production" }));
        wait(&mut s, "both plans", |s| s.pdm.in_flight() == 0);
        let Some(Dialog::Release(r)) = s.pdm.view.dialog.as_ref() else {
            panic!("the dialog");
        };
        assert_eq!(r.top.item, b);
        let plan = r.plan.as_ref().expect("its plan");
        assert!(
            plan.lines.iter().all(|l| l.item != a),
            "A's plan in B's dialog"
        );
        s.run("pdm.dismiss", Value::Null);
    }
}

/// Unlock from a notice unlocks the branch it names, never the document
/// in front: with nothing open on it, through the item the notice
/// carries.
#[test]
fn an_unlock_from_a_notice_unlocks_its_own_branch() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let x = add(&mut s, &srv, "Pump Housing");
    let xdoc = s.active().unwrap().id;
    let xl = link(&s);
    let xbranch = s.pdm_branch_of(&xl).expect("its branch");
    run(
        &mut s,
        "file.close",
        json!({ "doc": xdoc.0, "force": true }),
    )
    .unwrap();
    run(&mut s, "file.new", Value::Null).unwrap();
    change(&mut s);
    add(&mut s, &srv, "Impeller");
    let ydoc = s.active().unwrap().id;
    run(
        &mut s,
        "pdm.unlock",
        json!({ "branch": xbranch, "item": x }),
    )
    .unwrap();
    wait(&mut s, "the answer", |s| s.pdm.in_flight() == 0);
    assert!(
        matches!(s.pdm_access(ydoc), Access::Editing { .. }),
        "the document in front kept its lock"
    );
    s.pdm_load_item(x);
    wait(&mut s, "X unlocked", |s| {
        s.pdm
            .details
            .get(&x)
            .and_then(|d| d.item.as_ref())
            .is_some_and(|i| {
                i.branches
                    .iter()
                    .any(|b| b.id == xbranch && b.lock.is_none())
            })
    });
}

/// A drawing with edits not saved asks before it is unlocked, as a part
/// does.
#[test]
fn a_drawing_with_edits_asks_before_unlocking() {
    use crate::pdm_dialogs::Popover;
    use crate::pdm_docs::drawing_doc;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    add(&mut s, &srv, "Bracket");
    run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
    run(&mut s, "drawing.new_dialog", json!({ "views": "empty" })).unwrap();
    run(&mut s, "drawing.create", Value::Null).unwrap();
    let doc = drawing_doc(s.drawing().unwrap().id);
    run(
        &mut s,
        "pdm.add",
        json!({ "doc": doc.0, "project": srv.project, "title": "Bracket Drawing", "part_number": "PL-1001-D",
                "message": "Empty", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "the drawing added", |s| {
        s.pdm_link(doc).is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    s.drawing_mut().unwrap().modified = true;
    run(&mut s, "pdm.unlock", json!({ "doc": doc.0 })).unwrap();
    assert!(
        matches!(s.pdm.view.popover, Some(Popover::Unlock { .. })),
        "asked first"
    );
    assert!(matches!(s.pdm_access(doc), Access::Editing { .. }));
}

/// A branch started from a version an open assembly pins opens as a
/// document of its own: saving the working copy never re-points the
/// assembly's component to the branch.
#[test]
fn a_branch_from_a_pinned_version_leaves_the_pin() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let part = s.active().unwrap().id;
    run(
        &mut s,
        "pdm.release",
        json!({ "doc": part.0, "level": "production" }),
    )
    .unwrap();
    wait(&mut s, "the plan", |s| {
        matches!(&s.pdm.view.dialog,
            Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
    });
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "released", |s| {
        s.pdm.summary(item).is_some_and(|x| x.main.is_some())
    });
    let v1 = s.pdm.summary(item).unwrap().main.clone().unwrap().version;
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    wait(&mut s, "the assembly", |s| {
        s.active().is_some_and(|d| d.state.assembly.is_some())
    });
    let asm = s.active().unwrap().id;
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "the component", |s| {
        s.doc(asm)
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.components.len() == 1)
    });
    // its branch's own tab closed: let go at v1, it would show for v1
    run(&mut s, "file.close", json!({ "doc": part.0 })).unwrap();
    run(
        &mut s,
        "pdm.open_version",
        json!({ "item": item, "number": 1 }),
    )
    .unwrap();
    wait(&mut s, "the version open", |s| {
        s.pdm_active_link()
            .is_some_and(|l| l.line == Line::Version && l.version == v1)
    });
    let vdoc = s.active().unwrap().id;
    let vpath = s.active().unwrap().state.path.clone().unwrap();
    let before = s.documents.len();
    run(
        &mut s,
        "pdm.branch",
        json!({ "doc": vdoc.0, "name": "longer-boss" }),
    )
    .unwrap();
    wait(&mut s, "the branch open", |s| {
        s.documents.len() == before + 1
    });
    assert_eq!(
        s.doc(vdoc).unwrap().state.path.as_ref(),
        Some(&vpath),
        "the version stays"
    );
    let c = crate::pdm_refs::components(&s, s.doc(asm).unwrap());
    assert_eq!(
        (c[0].link.line, c[0].link.version),
        (Line::Version, v1),
        "still pinned"
    );
    let branch = s.documents.last().unwrap().id;
    assert!(
        s.pdm_link(branch).is_some_and(|l| l.editing),
        "the branch is the working copy"
    );
}

/// A commit asked for with a sketch open and a line drawn in it: the sketch
/// is accepted first, as OK accepts it, and goes with the rest.
#[test]
fn a_commit_with_a_sketch_open_accepts_it_first() {
    const W: f64 = 1200.0;
    const H: f64 = 900.0;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .to_string();
    run(&mut s, "selection.set", json!({ "object": top })).unwrap();
    run(&mut s, "sketch.new", Value::Null).unwrap();
    // a line drawn, the sketch left open: one only opened leaves the part
    // saved, nothing to save, and the commit went ahead
    run(&mut s, "sketch.line", Value::Null).unwrap();
    for p in [[0.0, 0.0], [20.0, 10.0]] {
        let d = s.active().unwrap();
        let (x, y) = d
            .camera
            .project(d.sketch_to_world(p).unwrap(), W, H)
            .unwrap();
        let m = crate::sketch_edit::Mods::default();
        s.sketch_pointer_move(x, y, W, H, m);
        s.sketch_click(x, y, W, H, m);
        s.settle();
    }
    run(&mut s, "sketch.cancel", Value::Null).unwrap();
    let r = run(
        &mut s,
        "pdm.commit",
        json!({ "doc": doc.0, "message": "With its line", "keep_lock": false }),
    );
    assert!(r.is_ok(), "{r:?}");
    wait(&mut s, "v2", |s| {
        (s.pdm.details.get(&item)).is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&doc)
    });
    assert!(s.sketch_editor().is_none(), "the sketch is closed");
    assert!(
        !s.has_unsaved_work(s.doc(doc).unwrap()),
        "its line went too"
    );
    wait(&mut s, "let go", |s| {
        matches!(s.pdm_access(doc), Access::Unlocked { .. })
    });
}

/// Save As of a working copy out of the cache writes a copy: the tab
/// stays the item's working copy, its file, its name and its unsaved
/// changes as they were.
#[test]
fn save_as_of_a_working_copy_writes_a_copy() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    let path = s.active().unwrap().state.path.clone().unwrap();
    change(&mut s);
    assert!(s.has_unsaved_work(s.active().unwrap()));
    let copy = srv.dir.join("Pump Housing copy.vola");
    run(
        &mut s,
        "file.save_as",
        json!({ "doc": doc.0, "path": copy.display().to_string() }),
    )
    .unwrap();
    assert!(copy.is_file(), "the copy written");
    let d = s.doc(doc).unwrap();
    assert_eq!(d.state.path.as_ref(), Some(&path), "the tab keeps its file");
    assert_eq!(d.state.label, "Pump Housing");
    assert!(s.has_unsaved_work(d), "its changes still to save");
    assert!(matches!(s.pdm_access(doc), Access::Editing { .. }));
}

/// Save As of a working copy into its own folder in the cache, under
/// another name, is refused: it would be a second file
/// beside the item's, in no version. The dialog starts outside the cache;
/// Save still saves the item's file where it is.
#[test]
fn save_as_into_the_cache_is_refused() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    let path = s.active().unwrap().state.path.clone().unwrap();
    change(&mut s);
    let beside = path.with_file_name("Pump Housing.vola");
    let r = run(
        &mut s,
        "file.save_as",
        json!({ "doc": doc.0, "path": beside.display().to_string() }),
    );
    assert!(r.unwrap_err().contains("Unable to save to this folder"));
    assert!(!beside.exists());
    assert_eq!(s.doc(doc).unwrap().state.path.as_ref(), Some(&path));
    s.files.native = true;
    run(&mut s, "file.save_as", json!({ "doc": doc.0 })).unwrap();
    match s.files.dialogs.last() {
        Some(crate::files::FileDialog::SaveAs { dir, .. }) => {
            assert!(!s.pdm_owns(dir), "{dir:?}")
        }
        other => panic!("no Save As: {other:?}"),
    }
    run(&mut s, "file.save", json!({ "doc": doc.0 })).unwrap();
    wait(&mut s, "saved", |s| {
        !s.has_unsaved_work(s.doc(doc).unwrap())
    });
    assert_eq!(s.doc(doc).unwrap().state.path.as_ref(), Some(&path));
}

/// An assembly using one item at two versions is not committed: a
/// version references an item once, so it says which and what to do,
/// before anything is written to the store.
#[test]
fn an_item_used_at_two_versions_is_said_before_committing() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bearing Cap");
    let part = s.active().unwrap().id;
    let release = |s: &mut AppState, label: &str| {
        run(
            s,
            "pdm.release",
            json!({ "doc": part.0, "level": "production" }),
        )
        .unwrap();
        wait(s, "the plan", |s| {
            matches!(&s.pdm.view.dialog,
                Some(crate::pdm_dialogs::Dialog::Release(r)) if r.plan.is_some())
        });
        run(s, "pdm.dialog", json!({ "what": "go" })).unwrap();
        let label = label.to_owned();
        wait(s, "released", |s| {
            s.pdm
                .summary(item)
                .and_then(|x| x.main.as_ref())
                .is_some_and(|m| m.label == label)
        });
        // its branch was let go: locked again to carry on
        wait(s, "let go", |s| {
            matches!(s.pdm_access(part), Access::Unlocked { .. })
        });
        run(s, "pdm.lock", json!({ "doc": part.0 })).unwrap();
        wait(s, "locked again", |s| {
            matches!(s.pdm_access(part), Access::Editing { .. })
        });
    };
    release(&mut s, "A");
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    wait(&mut s, "the assembly", |s| {
        s.active().is_some_and(|d| d.state.assembly.is_some())
    });
    let asm = s.active().unwrap().id;
    let count = |s: &AppState| {
        s.doc(asm)
            .and_then(|d| d.state.assembly.as_ref())
            .map_or(0, |a| a.components.len())
    };
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "the first", |s| count(s) == 1);
    let i = s.documents.iter().position(|d| d.id == part).unwrap();
    s.show_part(i);
    change(&mut s);
    run(
        &mut s,
        "pdm.commit",
        json!({ "doc": part.0, "message": "Taller", "keep_lock": true }),
    )
    .unwrap();
    wait(&mut s, "v2", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 2)
            && !s.pdm.docs.committing.contains(&part)
    });
    release(&mut s, "B");
    let i = s.documents.iter().position(|d| d.id == asm).unwrap();
    s.show_part(i);
    run(&mut s, "pdm.insert", json!({ "item": item })).unwrap();
    wait(&mut s, "the second", |s| count(s) == 2);
    assert_eq!(s.pdm_item_twice(asm).as_deref(), Some("Bearing Cap"));
    let r = run(
        &mut s,
        "pdm.add",
        json!({ "doc": asm.0, "project": srv.project, "title": "Pump Assembly",
                "part_number": "PL-PUMP", "message": "First", "keep_lock": true }),
    );
    let e = r.expect_err("refused");
    assert!(
        e.contains("Bearing Cap is used here at two versions"),
        "{e}"
    );
}

/// A working copy saved with work not committed, opened again (the app
/// quit meanwhile), offers Commit: what its file holds is asked once off
/// the UI thread, never read every frame.
#[test]
fn work_saved_and_not_committed_is_found_when_it_opens_again() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    add(&mut s, &srv, "Pump Housing");
    let doc = s.active().unwrap().id;
    let path = s.active().unwrap().state.path.clone().unwrap();
    change(&mut s);
    run(&mut s, "file.save", json!({ "doc": doc.0 })).unwrap();
    run(&mut s, "file.close", json!({ "doc": doc.0 })).unwrap();
    run(
        &mut s,
        "file.open",
        json!({ "path": path.display().to_string() }),
    )
    .unwrap();
    let again = s.active().unwrap().id;
    wait(&mut s, "what its file holds", |s| {
        s.pdm.docs.saved_work.contains_key(&again)
    });
    assert!(s.pdm_has_changes(again), "Commit offered");
}

/// A project's cards: a field clicked into and left as it was sends
/// nothing, so no override is made of nothing; two edits made quickly
/// both hold, each built on the one before.
#[test]
fn a_card_left_as_it_was_changes_nothing_and_quick_edits_both_hold() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    run(
        &mut s,
        "pdm.project_settings",
        json!({ "project": "Pump Line" }),
    )
    .unwrap();
    let project = srv.project;
    wait(&mut s, "its settings", |s| {
        s.pdm.admin.projects.contains_key(&project)
    });
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "admin.level.prototype.prefix" }),
    )
    .unwrap();
    assert!(s.pdm_commit_field());
    wait(&mut s, "quiet", |s| s.pdm.in_flight() == 0);
    assert!(
        s.pdm.admin.projects[&project]
            .overrides
            .as_ref()
            .is_none_or(|o| o == &Overrides::default()),
        "nothing overridden"
    );
    // two at once, the second sent before the first is answered
    s.run(
        "pdm.set_level",
        json!({ "level": "production", "what": "needed", "value": true }),
    );
    s.run(
        "pdm.set_level",
        json!({ "level": "production", "what": "approvers", "value": 2 }),
    );
    wait(&mut s, "both answered", |s| s.pdm.in_flight() == 0);
    let a = s.pdm.admin.projects[&project].effective.approval.production;
    assert_eq!((a.needed, a.approvers), (true, 2));
}

/// Invite… sent twice quickly (a double Enter) invites once, and shows
/// the password made.
#[test]
fn an_invite_is_sent_once() {
    use crate::pdm_admin::AdminDialog;
    use crate::pdm_dialogs::Dialog;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    run(&mut s, "pdm.invite", Value::Null).unwrap();
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "admin.invite_name", "text": "Fay Wong" }),
    )
    .unwrap();
    run(
        &mut s,
        "pdm.edit",
        json!({ "key": "admin.invite_email", "text": "fay@example.com" }),
    )
    .unwrap();
    let before = s.pdm.in_flight();
    s.run("pdm.dialog", json!({ "what": "go" }));
    s.run("pdm.dialog", json!({ "what": "go" }));
    assert_eq!(s.pdm.in_flight(), before + 1, "sent once");
    wait(&mut s, "the password", |s| {
        matches!(
            &s.pdm.view.dialog,
            Some(Dialog::Admin(AdminDialog::Invite { made: Some(_), .. }))
        )
    });
    assert!(s.pdm.last_error.is_none(), "{:?}", s.pdm.last_error);
}

/// Closing the PDM's tab leaves no page without a tab: with nothing
/// open the Start page shows, the Start tab's.
#[test]
fn a_closed_pdm_tab_leaves_no_page_without_its_tab() {
    use crate::app_state::PageTab;
    let mut s = state();
    let doc = s.active().unwrap().id;
    s.pdm.view.tab_open = true;
    s.page_tab = PageTab::Pdm;
    s.start_page = true;
    run(&mut s, "window.close_start", json!({ "page": "pdm" })).unwrap();
    assert_eq!(s.page_tab, PageTab::Start);
    assert!(!s.start_page, "the part shows");
    run(&mut s, "file.close", json!({ "doc": doc.0, "force": true })).unwrap();
    assert!(s.start_page);
    assert_eq!(s.page_tab, PageTab::Start, "the Start page, not the PDM's");
}

/// A line drawn in a new sketch on the top plane, the sketch closed.
fn sketch_with_a_line(s: &mut AppState, a: [f64; 2], b: [f64; 2]) {
    const W: f64 = 1200.0;
    const H: f64 = 900.0;
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .to_string();
    run(s, "selection.set", json!({ "object": top })).unwrap();
    run(s, "sketch.new", Value::Null).unwrap();
    run(s, "sketch.line", Value::Null).unwrap();
    for p in [a, b] {
        let d = s.active().unwrap();
        let (x, y) = d
            .camera
            .project(d.sketch_to_world(p).unwrap(), W, H)
            .unwrap();
        let m = crate::sketch_edit::Mods::default();
        s.sketch_pointer_move(x, y, W, H, m);
        s.sketch_click(x, y, W, H, m);
        s.settle();
    }
    run(s, "sketch.cancel", Value::Null).unwrap();
    run(s, "sketch.exit", Value::Null).unwrap();
}

/// Two versions compared on the item's page, each read
/// from its file by the engine and paired feature by feature by its
/// internal name: a sketch added with its line, one renamed; the one
/// compared with picked anew; Simple or Detailed; done.
#[test]
fn two_versions_compare_feature_by_feature() {
    use crate::pdm_compare::Described;
    use crate::pdm_diff::Change;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    change(&mut s);
    let item = add(&mut s, &srv, "Bracket");
    let doc = s.active().unwrap().id;
    let first = s.active().unwrap().state.part.as_ref().unwrap().features[0]
        .name
        .clone();
    let commit = |s: &mut AppState, message: &str, n: usize| {
        run(
            s,
            "pdm.commit",
            json!({ "doc": doc.0, "message": message, "keep_lock": true }),
        )
        .unwrap();
        wait(s, message, |s| {
            s.pdm
                .details
                .get(&item)
                .is_some_and(|d| d.versions.len() == n)
                && !s.pdm.docs.committing.contains(&doc)
        });
    };
    sketch_with_a_line(&mut s, [5.0, 5.0], [30.0, 9.0]);
    commit(&mut s, "A line", 2);
    run(&mut s, "part.rename", json!({ "feature": first.0 })).unwrap();
    for c in "Base".chars() {
        s.text_input(&c.to_string(), Some(c), false);
    }
    assert!(s.text_input("enter", None, false));
    s.settle();
    commit(&mut s, "Renamed", 3);

    // each version kept its features beside it at its commit, so comparing
    // reads those and never opens a file: v1's and v3's gone, they still
    // compare
    let vs: Vec<_> = s.pdm.details[&item].versions.iter().map(|v| v.id).collect();
    for v in &s.pdm.details[&item].versions {
        assert!(
            v.manifest.features.is_some(),
            "v{} kept its features",
            v.number
        );
    }
    let store = std::path::PathBuf::from(s.settings.pdm.store.trim());
    let cache = s.pdm_cache_root().unwrap();
    for v in [vs[0], vs[2]] {
        let folder = |root: &std::path::Path| root.join(item.0.to_string()).join(v.0.to_string());
        assert!(folder(&store).join(pdm_client::layout::FEATURES).is_file());
        for root in [&store, &cache] {
            let _ = std::fs::remove_file(folder(root).join(pdm_client::layout::FILE));
        }
    }

    // v1 with v3: the line's sketch added, the first one renamed
    run(
        &mut s,
        "pdm.compare_versions",
        json!({ "item": item, "versions": [1, 3] }),
    )
    .unwrap();
    let diff = |s: &AppState| {
        s.pdm
            .view
            .compare
            .as_ref()
            .and_then(|c| c.diff.as_ref())
            .map(|d| (d.0, d.1.clone()))
    };
    wait(&mut s, "v1 and v3 read", |s| diff(s).is_some());
    let (pair, d) = diff(&s).unwrap();
    assert_eq!(pair, (vs[0], vs[2]));
    assert_eq!(s.pdm_compared(), Some((item, vs[0], vs[2])));
    assert_eq!(d.counts(), (1, 1, 0), "{:?}", d.features);
    let renamed = d.features.iter().find(|r| r.name == first).unwrap();
    assert_eq!(renamed.change, Change::Changed);
    assert!(renamed.renamed);
    assert_eq!(renamed.after.as_ref().unwrap().label, "Base");
    let added = d
        .features
        .iter()
        .find(|r| r.change == Change::Added)
        .unwrap();
    let sk = added.sketch.as_ref().expect("a sketch, drawn");
    assert_eq!(sk.after.len(), 1, "its line");
    assert_eq!(sk.after[0].change, Change::Added);
    // versions are read once: both are kept
    assert!(matches!(
        s.pdm.compared.versions.get(&vs[0]),
        Some(Described::Read(_))
    ));

    // compared with v2 instead: the line was there, only the rename
    run(
        &mut s,
        "pdm.ui",
        json!({ "what": "compare_from", "version": vs[1] }),
    )
    .unwrap();
    wait(&mut s, "v2 read", |s| {
        diff(s).is_some_and(|(p, _)| p == (vs[1], vs[2]))
    });
    let (_, d) = diff(&s).unwrap();
    assert_eq!(d.counts(), (0, 1, 0));
    assert_eq!(
        d.features
            .iter()
            .filter(|r| r.change == Change::Changed)
            .map(|r| r.what())
            .collect::<Vec<_>>(),
        ["Renamed"]
    );
    run(
        &mut s,
        "pdm.ui",
        json!({ "what": "compare_view", "value": "detailed" }),
    )
    .unwrap();
    assert!(s.pdm.view.compare.as_ref().unwrap().detailed);
    run(&mut s, "pdm.ui", json!({ "what": "compare_close" })).unwrap();
    assert!(s.pdm_compared().is_none());

    // one named, as Compare… beside a version names it, from a list with its
    // page at the right: with the one it came from, whatever
    // version is open
    run(&mut s, "pdm.show", json!({ "page": "search" })).unwrap();
    let one = json!({ "item": item, "versions": [vs[1]] });
    run(&mut s, "pdm.compare_versions", one).unwrap();
    assert_eq!(s.pdm_compared(), Some((item, vs[0], vs[1])));
    // one of two that is not there is no version to compare
    let gone = json!({ "item": item, "versions": [1, 99] });
    assert!(run(&mut s, "pdm.compare_versions", gone).is_err());
}
