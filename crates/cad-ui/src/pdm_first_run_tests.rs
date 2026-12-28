//! Settings › the PDM the first time, as a person goes through it: keys typed into its fields, Tab
//! and Enter between them, the keychain's way (one in memory, asked on the worker as the system's
//! is), against a live server. Check, Tab, Sign In and Organisation Settings each do what they
//! should.

use crate::app_state::AppState;
use crate::files::tests::{run, state};
use crate::pdm_state::{Check, Link};
use crate::pdm_tests::{PASSWORD, server, wait};
use cad_brand::{PDM, pdm};
use serde_json::json;
use std::time::{Duration, Instant};

/// Keys typed into the open Settings field, each as the window gives it.
fn typed(s: &mut AppState, text: &str) {
    for ch in text.chars() {
        let k = ch.to_string();
        assert!(s.settings_key(&k, Some(ch), &k), "{ch:?} typed");
    }
}

/// A key with its modifiers (`shift-tab`, `cmd-a`).
fn key(s: &mut AppState, chord: &str) {
    let k = chord.rsplit('-').next().unwrap();
    assert!(s.settings_key(k, None, chord), "{chord} taken");
}

/// The field open for typing, if any.
fn open_field(s: &AppState) -> Option<String> {
    s.settings_view
        .as_ref()
        .and_then(|v| v.field.as_ref())
        .map(|f| f.key.clone())
}

/// Settings open at the PDM, the PDM turned on as its switch does.
fn settings_on(s: &mut AppState) {
    run(s, "window.settings", json!({ "page": "PDM" })).unwrap();
    run(
        s,
        "settings.set",
        json!({ "key": "pdm.enabled", "value": true }),
    )
    .unwrap();
}

#[test]
fn turned_on_it_starts_at_this_computers_address_and_checks_it() {
    let mut s = state();
    settings_on(&mut s);
    assert_eq!(s.settings.pdm.server, "127.0.0.1:7341");
    // asked by itself (a refusal from this computer answers at once)
    assert_ne!(s.pdm.check, Check::None);
    wait(&mut s, "Check's answer", |s| {
        !matches!(s.pdm.check, Check::Checking)
    });
    assert!(matches!(
        s.pdm.check,
        Check::Found { .. } | Check::Failed(_)
    ));
}

#[test]
fn tab_and_enter_go_from_field_to_field() {
    let mut s = state();
    settings_on(&mut s);
    run(&mut s, "settings.edit", json!({ "key": "pdm.server" })).unwrap();
    key(&mut s, "tab");
    assert_eq!(open_field(&s).as_deref(), Some("pdm.email"));
    typed(&mut s, "ada@example.com");
    key(&mut s, "enter");
    assert_eq!(open_field(&s).as_deref(), Some("pdm.password"));
    assert_eq!(s.pdm.email, "ada@example.com");
    key(&mut s, "shift-tab");
    assert_eq!(open_field(&s).as_deref(), Some("pdm.email"));
    key(&mut s, "shift-tab");
    assert_eq!(open_field(&s).as_deref(), Some("pdm.server"));
}

#[test]
fn the_first_run_typed_checks_signs_in_at_once_and_fills_the_store() {
    let Some(srv) = server() else { return };
    let mut s = state();
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pdm.cache", "value": srv.dir.join("first-run-cache").display().to_string() }),
    )
    .unwrap();
    settings_on(&mut s);
    // the address typed over the one it starts with, then Tab
    run(&mut s, "settings.edit", json!({ "key": "pdm.server" })).unwrap();
    key(&mut s, "cmd-a");
    typed(&mut s, srv.url.trim_start_matches("http://"));
    key(&mut s, "tab");
    assert_eq!(s.pdm.check, Check::Checking, "Checking… at once");
    assert_eq!(open_field(&s).as_deref(), Some("pdm.email"));
    // the keychain's read reconnects meanwhile: Check's answer still lands
    wait(&mut s, "Check's answer", |s| {
        !matches!(s.pdm.check, Check::Checking)
    });
    assert!(
        matches!(&s.pdm.check, Check::Found { org: Some(o), .. } if o == "Acme Engineering"),
        "{:?}",
        s.pdm.check
    );
    assert_eq!(
        s.pdm.hello.as_ref().map(|h| h.store_location.clone()),
        Some(srv.store.display().to_string()),
        "the store's place, said before signing in"
    );
    typed(&mut s, "ada@example.com");
    key(&mut s, "enter");
    typed(&mut s, PASSWORD);
    key(&mut s, "enter");
    // one Enter (one click) signs in, and says so at once
    assert!(s.pdm.signing_in, "Signing in…");
    assert_eq!(s.pdm.sign_in_error, None);
    wait(&mut s, "online", |s| s.pdm.online());
    assert_eq!(s.pdm.link, Link::Online);
    assert_eq!(
        s.settings.pdm.store,
        srv.store.display().to_string(),
        "the store filled from where the organisation says it is"
    );
    wait(&mut s, "the store checked", |s| {
        s.pdm.store == crate::pdm_state::StoreState::Reachable
    });
}

#[test]
fn check_says_soon_when_nothing_answers() {
    let mut s = state();
    settings_on(&mut s);
    let free = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr = format!("127.0.0.1:{free}");
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pdm.server", "value": addr }),
    )
    .unwrap();
    let t = Instant::now();
    wait(&mut s, "Check's answer", |s| {
        !matches!(s.pdm.check, Check::Checking)
    });
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(
        s.pdm.check,
        Check::Failed(cad_words::Text::verbatim(format!(
            "There is no {PDM} server at {addr}"
        )))
    );
}

#[test]
#[ignore = "draft: Sign In with nothing typed opens the Sign In dialog; this changes at its hardening"]
fn what_sign_in_refuses_is_said_beside_it() {
    let mut s = state();
    settings_on(&mut s);
    run(&mut s, "pdm.sign_in", json!({})).unwrap();
    assert_eq!(
        s.pdm.sign_in_error.as_ref().map(|e| e.english()).as_deref(),
        Some("Type your email and password to sign in")
    );
    assert!(!s.pdm.signing_in);
}

/// An address where something listens and never answers (a NAS that is
/// there and says nothing): the system takes the connection, nobody reads
/// the request. Kept open for as long as the test holds it.
fn silent() -> (std::net::TcpListener, String) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    (l, addr)
}

/// An address nothing listens at: refused at once.
fn refused() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().to_string()
}

/// The PDM turned on at `addr`, its address set first, so nothing asks
/// this computer's own (which may run a server).
fn on_at(s: &mut AppState, addr: &str) {
    for (k, v) in [("pdm.server", json!(addr)), ("pdm.enabled", json!(true))] {
        s.run_result("settings.set", json!({ "key": k, "value": v }))
            .unwrap();
    }
}

/// The answers that came back applied, without waiting for the rest (a
/// Check still under way), until `done` or a second.
fn ticks_until(s: &mut AppState, done: impl Fn(&AppState) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    while !done(s) && Instant::now() < deadline {
        s.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(5));
    }
    done(s)
}

/// Sign In at an address that never answers is refused within hello's
/// few seconds, not the half minute signing in waits for a server that
/// is there; the password stays typed to try again.
#[test]
fn sign_in_refuses_an_address_that_never_answers_within_seconds() {
    let mut s = state();
    let (_held, addr) = silent();
    on_at(&mut s, &addr);
    let t = Instant::now();
    s.run_result(
        "pdm.sign_in",
        json!({ "email": "ada@example.com", "password": "hunter2!" }),
    )
    .unwrap();
    assert!(s.pdm.signing_in, "Signing in… at once");
    wait(&mut s, "the refusal", |s| !s.pdm.signing_in);
    assert!(t.elapsed() < Duration::from_secs(6), "{:?}", t.elapsed());
    assert_eq!(
        s.pdm.sign_in_error.as_ref().map(|e| e.english()),
        Some(format!("There is no {PDM} server at {addr}"))
    );
    assert_eq!(s.pdm.link, Link::SignedOut);
    assert_eq!(s.pdm.password, "hunter2!", "kept to try again");
}

/// Cancel while signing in: the job ends at once (what it asked let go),
/// nothing of it applies after, and what was typed stays.
#[test]
#[ignore = "draft: Sign In with nothing typed opens the Sign In dialog; this changes at its hardening"]
fn sign_in_can_be_cancelled_while_it_runs() {
    let mut s = state();
    let (_held, addr) = silent();
    on_at(&mut s, &addr);
    // the keychain's read answered; Check still waits on the address
    assert!(ticks_until(&mut s, |s| s.pdm.link == Link::SignedOut));
    let before = s.pdm.in_flight();
    s.run_result(
        "pdm.sign_in",
        json!({ "email": "ada@example.com", "password": "hunter2!" }),
    )
    .unwrap();
    assert!(s.pdm.signing_in);
    assert_eq!(s.pdm.in_flight(), before + 1);
    s.run_result("pdm.sign_in", json!({ "cancel": true }))
        .unwrap();
    assert!(!s.pdm.signing_in, "Sign In again at once");
    assert!(
        ticks_until(&mut s, |s| s.pdm.in_flight() == before),
        "the sign-in's job ended at once, not after hello's seconds"
    );
    // everything else done: nothing of the sign-in came back
    wait(&mut s, "Check's answer", |s| {
        !matches!(s.pdm.check, Check::Checking)
    });
    assert!(!s.pdm.signing_in);
    assert_eq!(s.pdm.sign_in_error, None);
    assert_eq!(s.pdm.link, Link::SignedOut);
    assert_eq!(s.pdm.password, "hunter2!");
    // and it signs in again: refused this time, as nothing answers
    s.run_result("pdm.sign_in", json!({})).unwrap();
    assert!(s.pdm.signing_in);
    wait(&mut s, "the refusal", |s| !s.pdm.signing_in);
    assert_eq!(
        s.pdm.sign_in_error.as_ref().map(|e| e.english()),
        Some(format!("There is no {PDM} server at {addr}"))
    );
}

/// Another address typed while signing in: the sign-in, the old one's, is
/// let go, so Sign In works at once for the new one.
#[test]
#[ignore = "draft: Sign In with nothing typed opens the Sign In dialog; this changes at its hardening"]
fn another_address_lets_the_sign_in_go() {
    let mut s = state();
    let (_held, addr) = silent();
    on_at(&mut s, &addr);
    s.run_result(
        "pdm.sign_in",
        json!({ "email": "ada@example.com", "password": "hunter2!" }),
    )
    .unwrap();
    assert!(s.pdm.signing_in);
    let other = refused();
    s.run_result(
        "settings.set",
        json!({ "key": "pdm.server", "value": other }),
    )
    .unwrap();
    assert!(!s.pdm.signing_in);
    s.run_result("pdm.sign_in", json!({})).unwrap();
    assert!(s.pdm.signing_in, "not refused as one already running");
    wait(&mut s, "the refusal", |s| !s.pdm.signing_in);
    assert_eq!(
        s.pdm.sign_in_error.as_ref().map(|e| e.english()),
        Some(format!("No {PDM} server answers at {other}"))
    );
}

/// Turned on, the PDM that cannot start (its runtime refused) shows its
/// switch off and says why, never on over nothing running; a click tries
/// again. At launch Settings keeps it on for the next.
#[test]
fn the_switch_falls_back_off_when_pdm_cannot_start() {
    let mut s = state();
    s.settings.pdm.server = refused();
    s.pdm.debug_no_start = true;
    let r = s.run_result(
        "settings.set",
        json!({ "key": "pdm.enabled", "value": true }),
    );
    assert_eq!(
        r,
        Err(cad_words::Text::from(crate::pdm_state::COULD_NOT_START)),
        "said at Settings' foot"
    );
    assert!(!s.settings.pdm.enabled, "off, as nothing runs");
    assert!(s.pdm.start_failed, "the page says why");
    assert!(!s.pdm.on());
    // a click on the switch tries again
    s.pdm.debug_no_start = false;
    s.run_result(
        "settings.set",
        json!({ "key": "pdm.enabled", "value": true }),
    )
    .unwrap();
    assert!(s.settings.pdm.enabled && s.pdm.on());
    assert!(!s.pdm.start_failed);
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pdm.enabled", "value": false }),
    )
    .unwrap();

    // at launch: kept on in Settings, shown off, said; the switch, shown
    // off, turns it on (its click gives no value: flipped from what shows)
    let mut s = state();
    s.settings.pdm.server = refused();
    s.settings.pdm.enabled = true;
    s.pdm.debug_no_start = true;
    s.pdm_launch();
    assert!(s.pdm.start_failed && !s.pdm.on());
    assert!(s.settings.pdm.enabled, "kept for the next launch");
    assert_eq!(
        s.status_text().as_ref().map(|(m, e)| (m.as_str(), *e)),
        Some((crate::pdm_state::COULD_NOT_START.text(), true))
    );
    s.pdm.debug_no_start = false;
    s.run_result("settings.set", json!({ "key": "pdm.enabled" }))
        .unwrap();
    assert!(s.pdm.on() && s.settings.pdm.enabled);
}

/// Set Up on This Computer… from the PDM tab's card (or the palette)
/// opens its dialog, over the tab; and the tab shown signed out asks what answers at the address, for its card to say.
#[test]
#[ignore = "draft: Set Up on This Computer opens the container engine's dialog; this changes at its hardening"]
fn set_up_from_the_tab_opens_its_dialog_and_the_tab_checks_the_address() {
    let mut s = state();
    let addr = refused();
    on_at(&mut s, &addr);
    wait(&mut s, "Check's answer", |s| {
        !matches!(s.pdm.check, Check::Checking)
    });
    s.pdm.check = Check::None;
    run(&mut s, "pdm.show", json!({})).unwrap();
    assert_eq!(
        s.pdm.check,
        Check::Failed(cad_words::Text::verbatim(format!(
            "There is no {PDM} server at {addr}"
        )))
    );
    let ways = s.pdm.ways_in(&addr, "");
    assert!(ways.set_up && ways.set_up_first);
    assert!(s.settings_view.is_none());
    run(&mut s, "pdm.set_up", json!({ "what": "open" })).unwrap();
    assert!(s.pdm.here.open);
}

#[test]
fn organisation_settings_from_settings_shows_its_page() {
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    run(&mut s, "window.settings", json!({ "page": "PDM" })).unwrap();
    run(&mut s, "pdm.org_settings", json!({})).unwrap();
    assert!(s.settings_view.is_none(), "Settings steps aside");
    assert_eq!(s.page_tab, crate::app_state::PageTab::Org);
}

/// Keys as the window gives them while a PDM dialog is up.
fn dialog_keys(s: &mut AppState, chords: &[&str]) {
    for chord in chords {
        // a key typed alone is its own chord (`-` too)
        let k = match chord.rsplit_once('-') {
            Some((_, k)) if !k.is_empty() => k,
            _ => chord,
        };
        let ch = (k.chars().count() == 1).then(|| k.chars().next().unwrap());
        assert_eq!(s.modal_key(k, ch, chord), Some(true), "{chord} taken");
    }
}

/// The PDM field open for typing, if any.
fn pdm_field(s: &AppState) -> Option<&str> {
    s.pdm.view.field.as_ref().map(|f| f.key.as_str())
}

/// Add to the PDM asks what the part is and where it goes, nothing more (a
/// new part has nothing changed to describe and no lock to keep yet), and
/// Tab goes round its fields as a Mac dialog's does.
#[test]
fn adding_a_part_asks_only_what_it_is_and_tab_goes_round_its_fields() {
    use crate::pdm_dialogs::Dialog;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    let doc = s.active().unwrap().id;
    wait(&mut s, "the projects", |s| s.pdm.projects_loaded);
    run(&mut s, "pdm.commit", json!({ "doc": doc.0 })).unwrap();
    assert!(
        matches!(&s.pdm.view.dialog, Some(Dialog::Commit(c)) if c.add.is_some()),
        "{:?}",
        s.pdm.view.dialog
    );
    // the title first, then the part number, then round again
    assert_eq!(pdm_field(&s), Some("add.title"));
    dialog_keys(&mut s, &["tab"]);
    assert_eq!(pdm_field(&s), Some("add.part_number"));
    dialog_keys(&mut s, &["P", "L", "-", "2", "0", "0", "1", "tab"]);
    assert_eq!(pdm_field(&s), Some("add.title"));
    // tabbed into, its text is selected: typing replaces it
    dialog_keys(&mut s, &["B", "r", "a", "c", "k", "e", "t", "shift-tab"]);
    assert_eq!(pdm_field(&s), Some("add.part_number"));
    assert_eq!(s.pdm.view.text("add.title"), "Bracket");
    assert_eq!(s.pdm.view.text("add.part_number"), "PL-2001");
    // Enter adds: no message asked, its first version says it was added,
    // and it stays locked to whoever added it
    dialog_keys(&mut s, &["enter"]);
    assert_eq!(s.pdm.view.dialog, None);
    wait(&mut s, "the item added", |s| {
        s.pdm_active_link().is_some_and(|l| l.editing) && !s.pdm.docs.committing.contains(&doc)
    });
    let item = s.pdm_active_link().unwrap().item;
    wait(&mut s, "its first version", |s| {
        s.pdm
            .details
            .get(&item)
            .is_some_and(|d| d.versions.len() == 1)
    });
    let v1 = s.pdm.details[&item].versions[0].clone();
    assert_eq!(v1.message, concat!("Added to ", pdm!()));
    assert_eq!(v1.manifest.title, "Bracket");
    assert_eq!(v1.manifest.part_number.as_deref(), Some("PL-2001"));
    assert!(matches!(
        s.pdm_access(doc),
        crate::pdm_docs::Access::Editing { .. }
    ));

    // a commit still says what changed
    crate::pdm_tests::change(&mut s);
    run(&mut s, "pdm.commit", json!({ "doc": doc.0 })).unwrap();
    assert_eq!(pdm_field(&s), Some("commit.message"));
    assert_eq!(
        run(&mut s, "pdm.dialog", json!({ "what": "go" })),
        Err(cad_words::Text::verbatim(
            "Type what changed. This is the message for the new version."
        ))
    );
    run(&mut s, "pdm.dismiss", json!({})).unwrap();

    // Invite…'s two fields, round
    run(&mut s, "pdm.invite", json!({})).unwrap();
    assert_eq!(pdm_field(&s), Some("admin.invite_name"));
    dialog_keys(&mut s, &["tab"]);
    assert_eq!(pdm_field(&s), Some("admin.invite_email"));
    dialog_keys(&mut s, &["tab"]);
    assert_eq!(pdm_field(&s), Some("admin.invite_name"));
    // with no field typed, Tab goes into the dialog's first
    dialog_keys(&mut s, &["escape"]);
    run(&mut s, "pdm.invite", json!({})).unwrap();
    s.pdm_commit_field();
    dialog_keys(&mut s, &["shift-tab"]);
    assert_eq!(pdm_field(&s), Some("admin.invite_email"));
}

/// Add with a sketch open: the dialog says the sketch will be accepted first, nothing refuses it,
/// and its button accepts the sketch as Exit Sketch does, then adds. The sketch is kept, never
/// discarded.
#[test]
fn adding_with_a_sketch_open_accepts_it_first() {
    use crate::pdm_dialogs::Dialog;
    let Some(srv) = server() else { return };
    let mut s = srv.app("ada@example.com", "ada");
    let doc = s.active().unwrap().id;
    wait(&mut s, "the projects", |s| s.pdm.projects_loaded);
    run(&mut s, "selection.set", json!({ "object": "XY_Plane" })).unwrap();
    run(&mut s, "sketch.new", json!({})).unwrap();
    wait(&mut s, "the sketch open", |s| {
        s.active()
            .and_then(|d| d.session())
            .is_some_and(|x| x.sketch.is_some())
    });
    let sketch = s
        .active()
        .unwrap()
        .session()
        .unwrap()
        .sketch
        .clone()
        .unwrap();
    run(&mut s, "pdm.commit", json!({ "doc": doc.0 })).unwrap();
    assert!(
        matches!(&s.pdm.view.dialog, Some(Dialog::Commit(c)) if c.add.is_some()),
        "the dialog opens: {:?}",
        s.pdm.view.dialog
    );
    assert_eq!(
        s.pdm_outside_blocker(doc)
            .or_else(|| s.pdm_held_blocker(doc)),
        None,
        "the sketch open refuses nothing"
    );
    assert!(
        s.pdm_open_work(doc).is_some(),
        "the dialog says the sketch will be accepted"
    );
    s.pdm
        .view
        .texts
        .insert("add.title".into(), "Bracket".into());
    s.pdm
        .view
        .texts
        .insert("add.part_number".into(), "PL-2001".into());
    s.pdm.view.field = None;
    run(&mut s, "pdm.dialog", json!({ "what": "go" })).unwrap();
    wait(&mut s, "the sketch accepted and the item added", |s| {
        s.active().is_some_and(|d| d.session().is_none())
            && s.pdm_active_link().is_some_and(|l| l.editing)
            && !s.pdm.docs.committing.contains(&doc)
    });
    assert!(
        s.active().unwrap().state.objects.contains_key(&sketch),
        "the sketch is kept, never discarded"
    );
}
