//! The extension process's lifecycle against a real process: a small
//! Python extension (`tests/fixtures/echo`) is found, started, opened,
//! asks the host for the part's mesh and its mass, crashes on request,
//! and is started again by the host; one that dies before it is ready
//! says why. Skipped
//! (with a line) where `python3` cannot be found.

use cad_extension::connection::Outgoing;
use cad_extension::host::{Host, HostEvent};
use cad_extension::manifest::find_program;
use cad_extension::protocol::{
    ActionParams, MassBody, MassParams, MassResult, OpenParams, PartInfo, View, method,
};
use cad_extension::{Incoming, StartOptions};
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn fixtures(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
}

fn options() -> StartOptions {
    StartOptions {
        data_dir: std::env::temp_dir().join(format!("cad-ext-test-{}", std::process::id())),
        replay: true,
        app_version: "test".into(),
        env: Vec::new(),
    }
}

/// Polls until `want` holds for an event, or fails after 20 s.
fn wait_for(host: &mut Host, want: impl Fn(&HostEvent) -> bool) -> HostEvent {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        for e in host.poll(&|_| options()) {
            if want(&e) {
                return e;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for an extension event");
}

fn open(host: &Host, session: u64) -> View {
    let c = host.connection("echo").expect("running");
    c.call_blocking(
        method::OPEN,
        OpenParams {
            session,
            mode: "look".into(),
            part: PartInfo::default(),
            saved: json!({"clicks": 2}),
        },
    )
    .unwrap()
    .parse()
    .unwrap()
}

#[test]
fn start_talk_crash_and_start_again() {
    if find_program("python3").is_none() {
        eprintln!("skipped: no python3");
        return;
    }
    let mut host = Host::discover(&[fixtures("fixtures")]);
    assert_eq!(
        host.manifests().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["echo"]
    );
    assert!(!host.running("echo"));
    host.ensure("echo", &options(), false);
    assert!(host.starting("echo"));
    wait_for(
        &mut host,
        |e| matches!(e, HostEvent::Started(id) if id == "echo"),
    );

    // the saved state comes back as the extension's own
    let view = open(&host, 7);
    assert_eq!(
        (view.title.as_str(), &view.state),
        ("Echo 7", &json!({"clicks": 2}))
    );

    // an action answers, and an event arrives with the same view
    let c = host.connection("echo").unwrap().clone();
    let answered: View = c
        .call_blocking(
            method::ACTION,
            ActionParams {
                node: None,
                session: 7,
                action: "click".into(),
                args: json!(null),
            },
        )
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(answered.state, json!({"clicks": 3}));
    let event = wait_for(&mut host, |e| {
        matches!(e, HostEvent::Message(_, Incoming::Event { .. }))
    });
    let HostEvent::Message(_, Incoming::Event { event, params, .. }) = event else {
        unreachable!()
    };
    assert_eq!(event, method::VIEW);
    assert_eq!(params["view"]["state"]["clicks"], 3);

    // a refusal comes in the view answered, naming the button that asked
    let refused: View = c
        .call_blocking(
            method::ACTION,
            ActionParams {
                node: Some("looks/front".into()),
                session: 7,
                action: "refuse".into(),
                args: json!(null),
            },
        )
        .unwrap()
        .parse()
        .unwrap();
    let r = refused.refusal.expect("refused");
    assert_eq!(r.title, "Can't refuse less");
    let on = r.on.expect("what it answers");
    assert_eq!(
        (on.node.as_deref(), on.action.as_deref()),
        (Some("looks/front"), Some("refuse"))
    );

    // it asks for the part's mesh while the host waits for its answer
    let asking = c.call(
        method::ACTION,
        ActionParams {
            node: None,
            session: 7,
            action: "mesh".into(),
            args: json!(null),
        },
    );
    let request = wait_for(&mut host, |e| {
        matches!(e, HostEvent::Message(_, Incoming::Request { .. }))
    });
    let HostEvent::Message(_, Incoming::Request { id, method: m, .. }) = request else {
        unreachable!()
    };
    assert_eq!(m, method::PART_MESH);
    let positions = [0.0f32; 12];
    let triangles = [0u32, 1, 2, 0, 2, 3];
    c.respond(
        id,
        json!({"revision": 1, "bodies": [{"id": "B", "name": "Box", "triangles": 2}]}),
        &[
            Outgoing::f32s("positions", &positions, 3),
            Outgoing::u32s("triangles", &triangles, 3),
            Outgoing::u32s("bodies", &[0, 0], 1),
        ],
    )
    .unwrap();
    let view: View = futures::executor::block_on(asking)
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        serde_json::to_value(&view.pane.as_ref().unwrap().sections[0].controls[0]).unwrap()["rows"]
            [0]["value"],
        "2"
    );

    // it asks for the part's mass: the bodies it
    // names, the answer as the protocol's types say
    let asking = c.call(
        method::ACTION,
        ActionParams {
            node: None,
            session: 7,
            action: "mass".into(),
            args: json!({"bodies": ["B"]}),
        },
    );
    let request = wait_for(&mut host, |e| {
        matches!(e, HostEvent::Message(_, Incoming::Request { .. }))
    });
    let HostEvent::Message(
        _,
        Incoming::Request {
            id,
            method: m,
            params,
        },
    ) = request
    else {
        unreachable!()
    };
    assert_eq!(m, method::PART_MASS);
    let asked: MassParams = serde_json::from_value(params).unwrap();
    assert_eq!(asked.session, 7);
    assert_eq!(asked.bodies.as_deref(), Some(&["B".to_owned()][..]));
    let tensor = [[1.3e-7, 0.0, 0.0], [0.0, 1.3e-7, 0.0], [0.0, 0.0, 1.3e-7]];
    let answer = MassResult {
        revision: 1,
        bodies: vec![MassBody {
            id: "B".into(),
            name: "Box".into(),
            kind: "solid".into(),
            material: Some("Steel".into()),
            density: Some(7850.0),
            volume: Some(1000.0),
            area: 600.0,
            mass: Some(0.00785),
            centre: [0.0; 3],
            inertia: Some(tensor),
            note: None,
            overridden: false,
        }],
        mass: 0.00785,
        centre: Some([0.0; 3]),
        inertia: Some(tensor),
        unweighed: vec![],
    };
    c.respond(id, &answer, &[]).unwrap();
    let view: View = futures::executor::block_on(asking)
        .unwrap()
        .parse()
        .unwrap();
    let rows = &serde_json::to_value(&view.pane.as_ref().unwrap().sections[0].controls[0]).unwrap()
        ["rows"];
    assert_eq!(rows[1]["label"], "Mass");
    let echoed: MassResult = serde_json::from_str(rows[1]["value"].as_str().unwrap()).unwrap();
    assert_eq!(echoed, answer, "what the extension got");

    // a crash is reported with its last words, and the host starts it again
    let crashing = c.call(
        method::ACTION,
        ActionParams {
            node: None,
            session: 7,
            action: "crash".into(),
            args: json!(null),
        },
    );
    let stopped = wait_for(&mut host, |e| matches!(e, HostEvent::Stopped(..)));
    let HostEvent::Stopped(id, why) = stopped else {
        unreachable!()
    };
    assert_eq!(id, "echo");
    assert!(why.contains("stopped unexpectedly"), "{why}");
    // its own words behind Details, not in the sentence
    assert!(!why.contains("crashing as asked"), "{why}");
    let detail = host
        .slots
        .iter()
        .find(|s| s.manifest.id == "echo")
        .unwrap()
        .detail
        .clone();
    assert!(detail.is_some_and(|d| d.contains("crashing as asked")));
    assert!(futures::executor::block_on(crashing).is_err());
    wait_for(&mut host, |e| matches!(e, HostEvent::Started(_)));
    assert_eq!(open(&host, 8).title, "Echo 8");
    // a second crash within a minute waits for the user
    host.kill("echo");
    wait_for(&mut host, |e| matches!(e, HostEvent::Stopped(..)));
    std::thread::sleep(Duration::from_millis(100));
    assert!(host.poll(&|_| options()).is_empty());
    assert!(host.stopped("echo").is_some());
    host.ensure("echo", &options(), true);
    wait_for(&mut host, |e| matches!(e, HostEvent::Started(_)));
    host.stop_all();
    assert!(!host.running("echo"));
}

#[test]
fn one_that_dies_before_it_is_ready_says_why() {
    if find_program("python3").is_none() {
        eprintln!("skipped: no python3");
        return;
    }
    let mut host = Host::discover(&[fixtures("fixtures-silent")]);
    host.ensure("silent", &options(), false);
    let e = wait_for(&mut host, |e| matches!(e, HostEvent::Stopped(..)));
    let HostEvent::Stopped(_, why) = e else {
        unreachable!()
    };
    assert!(why.contains("could not start"), "{why}");
    assert!(!why.contains("about to fail"), "{why}");
    assert!(
        host.stopped_detail("silent")
            .is_some_and(|d| d.contains("about to fail"))
    );
    // not started again by itself: it never ran
    std::thread::sleep(Duration::from_millis(100));
    assert!(host.poll(&|_| options()).is_empty());
}
