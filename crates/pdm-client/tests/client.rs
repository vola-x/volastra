//! The client against a live server (`common`): opening versions, bad
//! files put back, sweeping, the connection.

mod common;

use common::*;
use pdm_client::layout::{self, FILE};
use pdm_client::store::Store;
use pdm_client::{Client, Error, Notice, PutBack, Server, files, http};
use pdm_protocol::methods::{GetMe, RevokeDevice};
use pdm_protocol::*;
use std::fs;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[tokio::test]
async fn a_version_opens_from_the_store_checked_and_then_from_the_cache() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let (item, v1) = w.item("Bracket", b"the bracket, version 1", vec![]).await;
    let c = w.client(&bea, "bea").await;
    let path = c.open(item, v1).await.unwrap();
    assert_eq!(path, c.cache().layout().file(item, v1));
    assert_eq!(fs::read(&path).unwrap(), b"the bracket, version 1");
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    // the cache's copy needs no store
    fs::remove_file(w.store.layout().file(item, v1)).unwrap();
    assert_eq!(c.open(item, v1).await.unwrap(), path);
}

#[tokio::test]
async fn what_a_version_references_comes_with_it_and_its_links_resolve() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let (part, pv) = w.item("Bracket", b"the bracket", vec![]).await;
    let (asm, av) = w
        .item(
            "Frame",
            b"the frame",
            vec![Reference {
                item: part,
                version: pv,
                follows: None,
                kind: RefKind::Component,
                count: 4,
                in_default: None,
                configurations: vec![],
                sets: vec![],
            }],
        )
        .await;
    let c = w.client(&bea, "bea").await;
    let path = c.open(asm, av).await.unwrap();
    let linked = path.parent().unwrap().join(layout::link(part, pv));
    assert_eq!(fs::read(&linked).unwrap(), b"the bracket");
    assert!(c.cache().held(part, pv).is_some());
}

#[tokio::test]
async fn a_bad_file_is_named_and_put_back_from_another_computers_cache() {
    let Some(w) = world().await else { return };
    let (bea, cy) = (w.person("Bea").await, w.person("Cy").await);
    let (item, v1) = w.item("Bracket", b"the real bracket", vec![]).await;
    let b = w.client(&bea, "bea").await;
    b.open(item, v1).await.unwrap();
    w.spoil(item, v1, b"saved over by hand");

    let c = w.client(&cy, "cy").await;
    let e = c.open(item, v1).await.unwrap_err();
    assert!(matches!(e, Error::BadFile { item: i, version: v, .. } if i == item && v == v1));
    let named = hear(&c, |n| matches!(n, Notice::BadFile { .. })).await;
    assert_eq!(
        named,
        Notice::BadFile {
            item,
            version: v1,
            path: w.store.layout().file(item, v1)
        }
    );
    assert!(c.cache().held(item, v1).is_none(), "nothing bad taken in");

    // Bea's app hears it and puts its copy back
    hear(&b, |n| is_event(n, |e| matches!(e, Event::FileBad { .. }))).await;
    let Notice::PutBack(PutBack { kept, .. }) = hear(&b, |n| matches!(n, Notice::PutBack(_))).await
    else {
        unreachable!()
    };
    let kept = kept.expect("the bad file kept beside");
    assert_eq!(fs::read(&kept).unwrap(), b"saved over by hand");
    assert!(
        kept.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(&format!("{FILE}.bad-")),
        "{kept:?}"
    );

    hear(&c, |n| {
        is_event(
            n,
            |e| matches!(e, Event::FilePutBack { version, .. } if *version == v1),
        )
    })
    .await;
    let path = c.open(item, v1).await.unwrap();
    assert_eq!(fs::read(path).unwrap(), b"the real bracket");
}

#[tokio::test]
async fn checking_the_store_puts_back_what_this_computer_holds() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let (item, v1) = w.item("Bracket", b"the bracket", vec![]).await;
    let b = w.client(&bea, "bea").await;
    b.open(item, v1).await.unwrap();
    assert_eq!(b.check_store().await.unwrap(), vec![]);

    fs::remove_file(w.store.layout().file(item, v1)).unwrap();
    let back = b.check_store().await.unwrap();
    assert_eq!(
        back,
        vec![PutBack {
            item,
            version: v1,
            kept: None
        }]
    );
    w.spoil(item, v1, b"wrong");
    let back = b.check_store().await.unwrap();
    assert!(back[0].kept.is_some());
    assert_eq!(
        fs::read(w.store.layout().file(item, v1)).unwrap(),
        b"the bracket"
    );

    // a copy in the cache gone bad is forgotten, not put back
    let mine = b.cache().layout().file(item, v1);
    files::writable(&mine).unwrap();
    fs::write(&mine, b"disk rot").unwrap();
    assert_eq!(b.check_store().await.unwrap(), vec![]);
    assert!(b.cache().held(item, v1).is_none());
    assert_eq!(
        fs::read(b.open(item, v1).await.unwrap()).unwrap(),
        b"the bracket"
    );
}

#[tokio::test]
async fn files_never_committed_are_swept_once_old_and_kept_a_while() {
    let Some(w) = world().await else { return };
    let days_ago = |d: u64| {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - d * 86_400;
        VersionId(uuid::Uuid::new_v7(uuid::Timestamp::from_unix(
            uuid::NoContext,
            secs,
            0,
        )))
    };
    // committed two days ago: stays
    let (kept_item, kept) = w
        .item_as("Bracket", b"committed", vec![], days_ago(2))
        .await;
    // written two days ago, never committed: swept
    let src = w.dir.join("uncommitted");
    fs::write(&src, b"never committed").unwrap();
    let (lost_item, lost) = (ItemId::new(), days_ago(2));
    w.store.put(lost_item, lost, &src).unwrap();
    // written just now, its commit perhaps on its way: stays
    let (new_item, new) = (ItemId::new(), VersionId::new());
    w.store.put(new_item, new, &src).unwrap();
    // a copy that stopped halfway two days ago, in a committed folder
    let temp = w
        .store
        .layout()
        .version(kept_item, kept)
        .join(format!(".{FILE}.{}.tmp", days_ago(2).0.simple()));
    fs::write(&temp, b"half").unwrap();

    let c = w.client(&w.ada, "ada").await;
    let swept = c.sweep(Duration::from_secs(86_400)).await.unwrap();
    assert_eq!(swept.versions, vec![(lost_item, lost)]);
    assert_eq!((swept.temps, swept.emptied), (1, 0));
    assert!(!w.store.layout().item(lost_item).exists());
    assert!(w.store.layout().file(kept_item, kept).exists());
    assert!(w.store.layout().file(new_item, new).exists());
    assert!(!temp.exists());
    // moved aside, not gone
    let swept_dir = w.store.layout().root().join(pdm_client::store::SWEPT);
    let batch = fs::read_dir(&swept_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        batch
            .join(lost_item.0.to_string())
            .join(lost.0.to_string())
            .join(FILE)
            .exists()
    );
    assert_eq!(
        c.sweep(Duration::from_secs(86_400)).await.unwrap().versions,
        vec![]
    );
}

/// A TCP proxy to the server that can be cut and mended, as a network
/// drops and comes back.
struct Proxy {
    addr: SocketAddr,
    up: Arc<AtomicBool>,
    pipes: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Proxy {
    async fn to(target: SocketAddr) -> Proxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let up = Arc::new(AtomicBool::new(true));
        let pipes: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let (u, p) = (up.clone(), pipes.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut inbound, _)) = listener.accept().await else {
                    return;
                };
                if !u.load(Ordering::SeqCst) {
                    continue;
                }
                p.lock().unwrap().push(tokio::spawn(async move {
                    if let Ok(mut outbound) = TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                }));
            }
        });
        Proxy { addr, up, pipes }
    }

    fn cut(&self) {
        self.up.store(false, Ordering::SeqCst);
        for p in self.pipes.lock().unwrap().drain(..) {
            p.abort();
        }
    }

    fn mend(&self) {
        self.up.store(true, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn the_connection_comes_back_by_itself_and_hears_what_it_missed() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let proxy = Proxy::to(w.addr).await;
    let via = Server::parse(&format!("http://{}", proxy.addr)).unwrap();
    let c = Client::connect(w.config(&bea, "bea", &via)).await.unwrap();
    hear(&c, |n| matches!(n, Notice::Online { .. })).await;
    c.call::<GetMe>(&Default::default()).await.unwrap();

    proxy.cut();
    hear(&c, |n| matches!(n, Notice::Offline { .. })).await;
    assert!(!c.is_online());
    let t = std::time::Instant::now();
    assert!(matches!(
        c.call::<GetMe>(&Default::default()).await,
        Err(Error::Offline(_))
    ));
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "a call while down fails at once"
    );
    let dee = w.person("Dee").await;

    proxy.mend();
    hear(&c, |n| matches!(n, Notice::Online { .. })).await;
    hear(&c, |n| {
        is_event(
            n,
            |e| matches!(e, Event::UserAdded { user } if user.id == dee.me.user.id),
        )
    })
    .await;
    c.call::<GetMe>(&Default::default()).await.unwrap();
}

#[tokio::test]
async fn away_from_the_server_the_cache_still_opens_as_it_last_said() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let (item, v1) = w.item("Bracket", b"the bracket", vec![]).await;
    let c = w.client(&bea, "bea").await;
    let path = c.open(item, v1).await.unwrap();
    let branch = c
        .call::<methods::GetItem>(&methods::OnItem { item })
        .await
        .unwrap()
        .branches[0]
        .id;
    let head = c.follow(item, Follow::Branch(branch)).await.unwrap();
    drop(c);
    let proxy = Proxy::to(w.addr).await;
    proxy.cut();
    let via = Server::parse(&format!("http://{}", proxy.addr)).unwrap();
    // never told who it is: nothing to start from
    let none = Client::connect(w.config(&bea, "bea", &via)).await;
    assert!(matches!(none, Err(Error::Offline(_))));
    // as it last said: the cache opens, what it holds opens, calls wait
    let mut cfg = w.config(&bea, "bea", &via);
    cfg.me = Some(bea.me.clone());
    let c = Client::connect(cfg).await.unwrap();
    assert_eq!(c.me().user.id, bea.me.user.id);
    assert!(!c.is_online());
    assert_eq!(c.cache().held(item, v1).map(|h| h.version), Some(v1));
    assert!(path.is_file());
    // and a head it followed, as it was
    assert_eq!(c.follow(item, Follow::Branch(branch)).await.unwrap(), head);
    assert!(matches!(
        c.call::<GetMe>(&Default::default()).await,
        Err(Error::Offline(_))
    ));
    proxy.mend();
    hear(&c, |n| matches!(n, Notice::Online { .. })).await;
    c.call::<GetMe>(&Default::default()).await.unwrap();
}

#[tokio::test]
async fn a_restart_hears_what_happened_while_cad_was_closed() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    drop(w.client(&bea, "bea").await);
    let cy = w.person("Cy").await;
    let c = w.client(&bea, "bea").await;
    hear(&c, |n| {
        is_event(
            n,
            |e| matches!(e, Event::UserAdded { user } if user.id == cy.me.user.id),
        )
    })
    .await;
}

#[tokio::test]
async fn a_computer_signed_out_elsewhere_is_told_and_stops() {
    let Some(w) = world().await else { return };
    let bea = w.person("Bea").await;
    let c = w.client(&bea, "bea").await;
    http::call::<RevokeDevice>(
        &w.server,
        &w.ada.token,
        &methods::OnDevice {
            device: bea.me.device.id,
        },
    )
    .await
    .unwrap();
    hear(&c, |n| matches!(n, Notice::SignedOut)).await;
    assert!(c.next().await.is_none(), "the connection has ended");
    let refused = Client::connect(w.config(&bea, "bea2", &w.server)).await;
    assert_eq!(
        refused.err().and_then(|e| e.code()),
        Some(ErrorCode::Unauthorised)
    );
}

#[tokio::test]
async fn signing_in_wrongly_says_why() {
    let Some(w) = world().await else { return };
    assert!(http::hello(&w.server).await.unwrap().set_up);
    let e = http::sign_in(
        &w.server,
        &SignIn {
            email: "ada@example.com".into(),
            password: "wrong".into(),
            device_name: "x".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code(), Some(ErrorCode::Unauthorised));
    let other = Store::create(w.dir.join("other"), StoreId::new()).unwrap();
    let mut cfg = w.config(&w.ada, "ada", &w.server);
    cfg.store = other.layout().root().to_path_buf();
    let c = Client::connect(cfg).await.unwrap();
    let (item, v) = w.item("Bracket", b"b", vec![]).await;
    assert!(matches!(c.open(item, v).await, Err(Error::WrongStore(_))));
}
