//! Tries updates on this computer alone: a server
//! on 127.0.0.1 hands out a list and a file, signed with a key made as it
//! starts and gone as it ends. Nothing is installed and nothing outside this
//! computer is asked. `cargo run -p cad-update --example trial`
//!
//! It says what each case came to and fails when one is not as it should be.

use cad_update::fetch::{Http, Stop, still};
use cad_update::list::signed_message;
use cad_update::{List, Source, Version, Why, choose, stage};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the server hands out by path, and the ranges it was asked for.
#[derive(Default)]
struct Served {
    files: Mutex<HashMap<String, Vec<u8>>>,
    ranges: Mutex<Vec<String>>,
    /// The next answer stops after this many bytes; 0: none does.
    cut: AtomicUsize,
}

async fn serve(l: tokio::net::TcpListener, s: Arc<Served>) {
    while let Ok((mut c, _)) = l.accept().await {
        let s = s.clone();
        tokio::spawn(async move {
            let mut head = Vec::new();
            let mut b = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match c.read(&mut b).await {
                    Ok(n) if n > 0 => head.extend_from_slice(&b[..n]),
                    _ => return,
                }
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
            let from = head
                .lines()
                .find_map(|l| l.strip_prefix("range: bytes=")?.strip_suffix('-'))
                .and_then(|n| n.parse::<usize>().ok());
            if let Some(n) = from {
                s.ranges.lock().unwrap().push(format!("{path} from {n}"));
            }
            let end = "connection: close\r\n\r\n";
            if let Some(to) = path.strip_prefix("/moved") {
                let r =
                    format!("HTTP/1.1 302 Found\r\nlocation: {to}\r\ncontent-length: 0\r\n{end}");
                let _ = c.write_all(r.as_bytes()).await;
                return;
            }
            if path == "/away" {
                let r = format!(
                    "HTTP/1.1 302 Found\r\nlocation: http://example.com/x\r\ncontent-length: 0\r\n{end}"
                );
                let _ = c.write_all(r.as_bytes()).await;
                return;
            }
            let Some(body) = s.files.lock().unwrap().get(&path).cloned() else {
                let r = format!("HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n{end}");
                let _ = c.write_all(r.as_bytes()).await;
                return;
            };
            let at = from.unwrap_or(0).min(body.len());
            let (status, range) = match from {
                Some(_) => (
                    "206 Partial Content",
                    format!(
                        "content-range: bytes {at}-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    ),
                ),
                None => ("200 OK", String::new()),
            };
            let body = &body[at..];
            let r = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\n{range}{end}",
                body.len()
            );
            let _ = c.write_all(r.as_bytes()).await;
            let cut = s.cut.swap(0, Ordering::SeqCst);
            let n = if cut > 0 {
                cut.min(body.len())
            } else {
                body.len()
            };
            let _ = c.write_all(&body[..n]).await;
            let _ = c.shutdown().await;
        });
    }
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap_or_else(|| panic!("{s} is a version"))
}

fn release(version: &str, api: u32) -> Value {
    json!({ "version": version, "api": api, "engine": 1, "a_later_field": true,
            "files": { "sys": { "url": "u", "size": 1, "sha256": "" } } })
}

struct Cases(u32);

impl Cases {
    fn case(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "ok  " } else { "BAD " });
        self.0 += u32::from(!ok);
    }
}

#[tokio::main]
async fn main() {
    let mut t = Cases(0);

    // --- versions
    let order = [
        "0.0.9",
        "0.0.10-preview",
        "0.0.10-preview.2",
        "0.0.10-preview.10",
        "0.0.10",
        "0.1.0",
    ];
    t.case(
        "versions in order",
        order.windows(2).all(|w| v(w[0]) < v(w[1])),
    );
    t.case(
        "no version that is a path, or spelt two ways",
        [
            "",
            "1.2",
            "1.2.3.4",
            "1.2.3-",
            "1.2.3-a/b",
            "1.2.3-..",
            "../1.2.3",
            "01.2.3",
            "v1.2.3",
        ]
        .iter()
        .all(|s| Version::parse(s).is_none()),
    );
    t.case("this build has one", Version::this().is_some());
    let published = concat!(env!("CARGO_MANIFEST_DIR"), "/../../releases.json");
    let published = std::fs::read(published).expect("releases.json");
    t.case(
        "the repository's list reads, and has a file for each system",
        List::read(&published, None, &[], 0).is_ok_and(|l| {
            l.releases.iter().all(|r| {
                ["macos-arm64", "linux-x86_64", "windows-x86_64"]
                    .iter()
                    .all(|s| r.files.contains_key(*s))
            })
        }),
    );
    t.case(
        "the published list is asked",
        Source::here().is_some_and(|s| s.address == cad_brand::RELEASES),
    );

    // --- the list
    let pair = |b: &[u8]| Ed25519KeyPair::from_pkcs8(b).expect("a key just made");
    let rng = ring::rand::SystemRandom::new();
    let ours = pair(
        Ed25519KeyPair::generate_pkcs8(&rng)
            .expect("a key")
            .as_ref(),
    );
    let other = pair(
        Ed25519KeyPair::generate_pkcs8(&rng)
            .expect("a key")
            .as_ref(),
    );
    let public = |k: &Ed25519KeyPair| <[u8; 32]>::try_from(k.public_key().as_ref()).expect("32");
    let keys = [public(&other), public(&ours)];
    let mut withdrawn = release("0.0.14", 25);
    withdrawn["withdrawn"] = json!(true);
    let mut elsewhere = release("0.0.15", 25);
    elsewhere["files"] = json!({ "another": { "url": "u", "size": 1, "sha256": "" } });
    let text = |format: u32, serial: u64, releases: Value| {
        json!({ "format": format, "serial": serial, "releases": releases })
            .to_string()
            .into_bytes()
    };
    let all = json!([
        release("0.0.11", 24),
        release("0.0.13", 25),
        release("0.0.12", 24),
        withdrawn,
        elsewhere
    ]);
    let list = text(1, 5, all);
    let sig = ours.sign(&signed_message(&list));
    let sig = sig.as_ref();
    let read = List::read(&list, Some(sig), &keys, 5);
    t.case(
        "a signed list, a field it does not know passed over",
        read.is_ok(),
    );
    let not_ours = |r: Result<List, Why>| matches!(r, Err(Why::NotOurs(_)));
    let mut changed = list.clone();
    let n = changed.len();
    changed[n / 2] ^= 1;
    t.case(
        "a changed byte",
        not_ours(List::read(&changed, Some(sig), &keys, 0)),
    );
    t.case(
        "another's key",
        not_ours(List::read(&list, Some(sig), &keys[..1], 0)),
    );
    t.case(
        "a key, and no signature",
        not_ours(List::read(&list, None, &keys, 0)),
    );
    t.case(
        "no key: no signature asked for",
        List::read(&list, None, &[], 5).is_ok(),
    );
    t.case(
        "no key: an older list still refused",
        matches!(List::read(&list, None, &[], 6), Err(Why::OldList { .. })),
    );
    let mut link = b"imbrex-link v0.0.13\n".to_vec();
    link.extend_from_slice(&list);
    t.case(
        "a signature made for Imbrex Link",
        not_ours(List::read(&list, Some(ours.sign(&link).as_ref()), &keys, 0)),
    );
    t.case(
        "an older list served again",
        matches!(
            List::read(&list, Some(sig), &keys, 6),
            Err(Why::OldList { serial: 5, seen: 6 })
        ),
    );
    let later = json!({ "format": 2, "releases": "otherwise" })
        .to_string()
        .into_bytes();
    t.case(
        "a later format, said as that",
        matches!(
            List::read(
                &later,
                Some(ours.sign(&signed_message(&later)).as_ref()),
                &keys,
                0
            ),
            Err(Why::NewerFormat(2))
        ),
    );

    // --- which one
    let list = read.expect("read above");
    let pick = |this: &str, api, server| {
        choose(&list, &v(this), api, "sys", server)
            .map(|o| (o.release.version.to_string(), o.stops_sync))
    };
    let is = |got: Option<(String, bool)>, version: &str, stops: bool| {
        got == Some((version.into(), stops))
    };
    t.case(
        "no server: the newest not withdrawn, with a file",
        is(pick("0.0.10", 24, None), "0.0.13", false),
    );
    t.case(
        "a server of this API: the newest that keeps sync",
        is(pick("0.0.10", 24, Some(24)), "0.0.12", false),
    );
    t.case(
        "a server of a newer API: the one that speaks it",
        is(pick("0.0.12", 24, Some(25)), "0.0.13", false),
    );
    t.case(
        "only one that stops sync: said",
        is(pick("0.0.12", 24, Some(24)), "0.0.13", true),
    );
    t.case(
        "sync off already: nothing to stop",
        is(pick("0.0.12", 24, Some(23)), "0.0.13", false),
    );
    t.case("the newest already", pick("0.0.13", 25, None).is_none());
    t.case(
        "a newer one than any",
        pick("0.1.0", 25, Some(24)).is_none(),
    );

    // --- over the network, on this computer
    let dir = std::env::temp_dir().join(format!("cad-update-trial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let served = Arc::new(Served::default());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let at = format!("http://{}", l.local_addr().expect("bound"));
    tokio::spawn(serve(l, served.clone()));
    let put = |path: &str, b: &[u8]| {
        served.files.lock().unwrap().insert(path.into(), b.to_vec());
    };
    let bytes: Vec<u8> = (0..3_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let sha: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let file = |path: &str| cad_update::File {
        url: format!("{at}{path}"),
        size: bytes.len() as u64,
        sha256: sha.clone(),
    };
    put("/app.bin", &bytes);
    let small = text(1, 9, json!([release("9.9.9", 1)]));
    put("/releases.json", &small);
    put(
        "/releases.json.sig",
        ours.sign(&signed_message(&small)).as_ref(),
    );
    let http = Http::default();
    let stop = Stop::default();
    let source = Source {
        address: format!("{at}/releases.json"),
        keys: keys.to_vec(),
    };
    t.case(
        "the list, fetched and checked",
        http.list(&source, 0).await.is_ok_and(|l| l.serial == 9),
    );

    put("/unsigned.json", &small);
    let unsigned = |keys: Vec<[u8; 32]>| Source {
        address: format!("{at}/unsigned.json"),
        keys,
    };
    t.case(
        "no key: the list alone is asked for",
        http.list(&unsigned(Vec::new()), 0).await.is_ok(),
    );
    t.case(
        "a key, and no signature there: refused",
        http.list(&unsigned(keys.to_vec()), 0).await.is_err(),
    );

    let to = dir.join("whole");
    let mut last = 0;
    let r = http
        .download(&file("/app.bin"), &to, &stop, |n| last = n)
        .await;
    t.case(
        "a file, its bytes counted",
        r.is_ok() && last == bytes.len() as u64,
    );
    t.case(
        "it is the file",
        std::fs::read(&to).is_ok_and(|b| b == bytes),
    );

    let to = dir.join("cut");
    served.cut.store(1_000_000, Ordering::SeqCst);
    let r = http.download(&file("/app.bin"), &to, &stop, |_| {}).await;
    let had = match r {
        Err(Why::CutOff { had, .. }) => had,
        _ => 0,
    };
    t.case(
        "cut off: what came is kept, no whole file",
        had > 0 && !to.exists(),
    );
    let r = http.download(&file("/app.bin"), &to, &stop, |_| {}).await;
    let asked = served
        .ranges
        .lock()
        .unwrap()
        .contains(&format!("/app.bin from {had}"));
    t.case(
        "carried on from there",
        r.is_ok() && asked && std::fs::read(&to).is_ok_and(|b| b == bytes),
    );
    t.case(
        "still the same before it is installed",
        matches!(still(&to, &file("/")).await, Ok(true)),
    );
    std::fs::write(&to, b"changed on the disk").expect("writes");
    t.case(
        "changed on the disk since",
        matches!(still(&to, &file("/")).await, Ok(false)),
    );

    let mut bad = bytes.clone();
    bad[2_000_000] ^= 1;
    put("/bad.bin", &bad);
    let to = dir.join("bad");
    let r = http.download(&file("/bad.bin"), &to, &stop, |_| {}).await;
    let left = to.exists() || dir.join("bad.part").exists();
    t.case(
        "a changed file refused, nothing of it kept",
        matches!(r, Err(Why::NotOurs(_))) && !left,
    );
    let mut long = bytes.clone();
    long.push(0);
    put("/long.bin", &long);
    let r = http
        .download(&file("/long.bin"), &dir.join("long"), &stop, |_| {})
        .await;
    t.case(
        "a longer file refused",
        r.is_err() && !dir.join("long").exists(),
    );
    let r = http
        .download(&file("/none"), &dir.join("none"), &stop, |_| {})
        .await;
    t.case(
        "not there",
        matches!(r, Err(Why::Refused { status: 404, .. })),
    );
    let r = http
        .download(&file("/moved/app.bin"), &dir.join("moved"), &stop, |_| {})
        .await;
    t.case("sent on to another address", r.is_ok());
    let r = http
        .download(&file("/away"), &dir.join("away"), &stop, |_| {})
        .await;
    t.case(
        "sent on to a plain address elsewhere: not asked",
        matches!(r, Err(Why::Address(_))),
    );
    let halt = Stop::default();
    halt.store(true, Ordering::SeqCst);
    let r = http
        .download(&file("/app.bin"), &dir.join("halt"), &halt, |_| {})
        .await;
    t.case("stopped", matches!(r, Err(Why::Stopped)));

    // --- unpacked
    #[cfg(target_os = "macos")]
    {
        let version = v("9.9.9");
        let folder = stage::folder(&dir, &version);
        std::fs::create_dir_all(&folder).expect("a folder");
        let made = dir.join(stage::app_name());
        std::fs::create_dir_all(made.join("Contents/MacOS")).expect("a folder");
        std::fs::write(made.join("Contents/MacOS/x"), "x").expect("writes");
        let zip = folder.join("app.zip");
        let zipped = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .args([&made, &zip])
            .status();
        let app = stage::unpack(&zip);
        t.case(
            "unpacked",
            zipped.is_ok_and(|s| s.success())
                && app
                    .as_ref()
                    .is_ok_and(|a| a.join("Contents/MacOS/x").is_file())
                && !folder.join("unpacking").exists(),
        );
        let app = app.expect("unpacked above");
        t.case(
            "signed by nobody: refused",
            stage::check_bundle(&app, &made, &version).is_err(),
        );
        // ad hoc, as releases are now
        let bundle = |name: &str, id: &str, says: &str| {
            let app = dir.join("adhoc").join(name);
            let c = app.join("Contents");
            std::fs::create_dir_all(c.join("MacOS")).expect("a folder");
            std::fs::copy("/usr/bin/true", c.join("MacOS/x")).expect("copies");
            std::fs::write(
                c.join("Info.plist"),
                format!(
                    "<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>x</string>\
                     <key>CFBundleIdentifier</key><string>{id}</string>\
                     <key>CFBundleShortVersionString</key><string>{says}</string></dict></plist>"
                ),
            )
            .expect("writes");
            let s = std::process::Command::new("/usr/bin/codesign")
                .args(["-f", "-s", "-"])
                .arg(&app)
                .output()
                .expect("codesign");
            assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
            app
        };
        let was = bundle("was.app", "a.trial", "9.9.8");
        let new = bundle("new.app", "a.trial", "9.9.9");
        let r = stage::check_bundle(&new, &was, &version);
        t.case("ad hoc over ad hoc: taken", r.is_ok());
        t.case(
            "of another version than the list says: refused",
            stage::check_bundle(&new, &was, &v("9.9.7")).is_err(),
        );
        let other = bundle("other.app", "another.app", "9.9.9");
        t.case(
            "another app: refused",
            stage::check_bundle(&other, &was, &version).is_err(),
        );
        std::fs::write(new.join("Contents/MacOS/x"), "changed").expect("writes");
        t.case(
            "changed since it was signed: refused",
            matches!(
                stage::check_bundle(&new, &was, &version),
                Err(Why::NotOurs(_))
            ),
        );
        // TRIAL_SIGNED names an app some developer signed, to stand for the
        // installed one: only read
        if let Some(theirs) = std::env::var_os("TRIAL_SIGNED").map(std::path::PathBuf::from) {
            let apple = std::path::Path::new("/System/Applications/Calculator.app");
            t.case(
                "signed by another developer: refused",
                matches!(
                    stage::check_bundle(apple, &theirs, &version),
                    Err(Why::NotOurs(_))
                ),
            );
            // past its signature, stopped at its version alone
            t.case(
                "signed by the same: only its version is wrong",
                matches!(
                    stage::check_bundle(&theirs, &theirs, &version),
                    Err(Why::Unpack(_))
                ),
            );
        }
        std::fs::write(folder.join("not.zip"), "no zip").expect("writes");
        t.case(
            "not an archive",
            matches!(stage::unpack(&folder.join("not.zip")), Err(Why::Unpack(_))),
        );
        std::fs::create_dir_all(stage::updates(&dir).join("not a version")).expect("a folder");
        stage::tidy(&dir, |v| *v == version);
        let kept = folder.exists();
        stage::tidy(&dir, |_| false);
        t.case(
            "tidied: only versions' folders not kept",
            kept && !folder.exists() && stage::updates(&dir).join("not a version").exists(),
        );
    }

    #[cfg(unix)]
    installs(&mut t, &dir.join("installs"));

    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "{}",
        if t.0 == 0 {
            "all as they should be".to_owned()
        } else {
            format!("{} BAD", t.0)
        }
    );
    std::process::exit(i32::from(t.0 > 0));
}

/// The exchange, on two folders with a file each. A shell stands for the app:
/// it writes the mark the app will.
#[cfg(unix)]
fn installs(t: &mut Cases, dir: &std::path::Path) {
    use cad_update::install::{
        Came, Outcome, Place, Plan, System, Waits, install_with, installed, kept, outcome,
    };
    /// This system's exchange, or Windows' way with a shell for its
    /// installer; the app opened is a shell too.
    struct Tried<'a> {
        installer: Option<&'a str>,
        open: &'a dyn Fn(&Path) -> std::io::Result<()>,
    }
    impl Place for Tried<'_> {
        fn put(&self, plan: &Plan, dir: &Path) -> std::io::Result<()> {
            let Some(does) = self.installer else {
                return System.put(plan, dir);
            };
            let run = || {
                let s = std::process::Command::new("sh")
                    .args(["-c", does])
                    .current_dir(&plan.installed)
                    .status()?;
                s.success()
                    .then_some(())
                    .ok_or_else(|| std::io::Error::other("the installer failed"))
            };
            kept::put(run, &kept::folder(dir), &plan.installed)
        }
        fn back(&self, plan: &Plan, dir: &Path) -> std::io::Result<()> {
            match self.installer {
                Some(_) => kept::back(&kept::folder(dir), &plan.installed),
                None => System.back(plan, dir),
            }
        }
        fn open(&self, app: &Path, _: &[std::path::PathBuf]) -> std::io::Result<()> {
            (self.open)(app)
        }
    }
    use std::path::Path;
    use std::time::Duration;
    let waits = Waits {
        end: Duration::from_millis(1500),
        start: Duration::from_millis(700),
        open: Duration::from_millis(1500),
    };
    // what the new app does as it starts, and whether the old one ends
    let way = |installer: Option<&'static str>,
               does: &'static str,
               ends: bool|
     -> (Outcome, String, bool, Vec<String>) {
        let _ = std::fs::remove_dir_all(dir);
        let updates = stage::updates(dir);
        let (old, new) = (
            dir.join("Applications/App.app"),
            updates.join("0.0.2/App.app"),
        );
        for (d, says) in [(&old, "old"), (&new, "new")] {
            std::fs::create_dir_all(d).expect("a folder");
            std::fs::write(d.join("which"), says).expect("writes");
        }
        std::fs::create_dir_all(old.join("in/side")).expect("a folder");
        std::fs::write(old.join("in/side/file"), "old").expect("writes");
        if installer.is_some() {
            kept::keep(&old, &kept::folder(&updates)).expect("copied");
        }
        let mut app = std::process::Command::new("sleep")
            .arg(if ends { "0.4" } else { "4" })
            .spawn()
            .expect("sleep");
        let ends = app.id();
        // waited for as launchd does, or it would stay in the list
        let waited = std::thread::spawn(move || app.wait());
        let at = updates.join("plan.json");
        let plan = Plan {
            ends,
            installed: old.clone(),
            staged: new.clone(),
            from: v("0.0.1"),
            to: v("0.0.2"),
            open: Vec::new(),
        };
        std::fs::write(&at, serde_json::to_vec(&plan).expect("json")).expect("writes");
        let which = |d: &Path| std::fs::read_to_string(d.join("which")).unwrap_or_default();
        let opened = std::cell::RefCell::new(Vec::new());
        let open = |app: &Path| {
            let says = which(app);
            if says == "new" {
                let mut c = std::process::Command::new("sh");
                c.args(["-c", does]).current_dir(&updates);
                let mut c = c.spawn()?;
                std::thread::spawn(move || c.wait());
            }
            opened.borrow_mut().push(says);
            Ok(())
        };
        let place = Tried {
            installer,
            open: &open,
        };
        let came = install_with(&at, &waits, &place).expect("carried out");
        let told = outcome(dir);
        let clean = !at.exists() && told.as_ref() == Some(&came) && outcome(dir).is_none();
        let r = (came, which(&old), clean, opened.into_inner());
        drop(waited);
        r
    };
    let run = |does, ends| way(None, does, ends);
    let (o, which, clean, opened) = run(
        "echo started $$ > mark; sleep 0.3; echo opened $$ > mark; sleep 1",
        true,
    );
    t.case(
        "installed once the old one ended",
        o.came == Came::Installed && which == "new" && opened == ["new"],
    );
    t.case("nothing left but what came of it, told once", clean);
    let (o, which, _, opened) = run("exit 1", true);
    t.case(
        "did not start: the old one put back and opened",
        o.came == Came::PutBack && which == "old" && opened == ["new", "old"],
    );
    let (o, which, _, _) = run("echo started $$ > mark; sleep 0.3; exit 1", true);
    t.case(
        "ended before it opened: put back",
        o.came == Came::PutBack && which == "old",
    );
    let (o, which, _, _) = run("echo started $$ > mark; sleep 3", true);
    t.case(
        "slow but running: left in place",
        o.came == Came::Installed && which == "new",
    );
    let (o, which, _, opened) = run("true", false);
    t.case(
        "the old one did not quit: nothing changed",
        o.came == Came::NotInstalled && which == "old" && opened.is_empty(),
    );
    t.case(
        "a build from source cannot be updated",
        installed(&std::env::current_exe().expect("this")).is_err(),
    );

    // --- Windows' way
    let puts = Some("printf new > which; rm -r in");
    let opens = "echo started $$ > mark; echo opened $$ > mark; sleep 1";
    let (o, which, clean, opened) = way(puts, opens, true);
    t.case(
        "by an installer: installed",
        o.came == Came::Installed && which == "new" && clean && opened == ["new"],
    );
    // the old one whole again, what the installer removed too
    let whole = || {
        let apps = dir.join("Applications");
        std::fs::read_to_string(apps.join("App.app/in/side/file")).is_ok_and(|t| t == "old")
            && std::fs::read_dir(&apps).is_ok_and(|d| d.count() == 1)
            && kept::folder(&stage::updates(dir)).is_dir()
    };
    let (o, which, _, opened) = way(puts, "exit 1", true);
    t.case(
        "by an installer, did not start: the copy put back and opened",
        o.came == Came::PutBack && which == "old" && whole() && opened == ["new", "old"],
    );
    let halfway = Some("printf new > which; rm -r in; exit 1");
    let (o, which, _, opened) = way(halfway, opens, true);
    t.case(
        "an installer that fails halfway: the copy put back and opened",
        o.came == Came::NotInstalled && which == "old" && whole() && opened == ["old"],
    );
    kept::forget(&stage::updates(dir));
    t.case(
        "the copy goes once it is not needed",
        !kept::folder(&stage::updates(dir)).exists(),
    );
}
