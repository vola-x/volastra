//! A live server on a throwaway Postgres (`pdm_testing`), with a store
//! and each person's cache in folders of their own, and what the client's
//! tests start from. Without Postgres a test says it was skipped.

#![allow(dead_code)]

use pdm_client::store::Store;
use pdm_client::{Client, Config, Notice, Server, files, http};
use pdm_protocol::methods::{AddItem, AddProject, AddUser, SetRole as SetRoleMethod};
use pdm_protocol::*;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const PASSWORD: &str = "correct horse battery";
pub const WAIT: Duration = Duration::from_secs(10);

/// A server, its org's store, its first user and a project.
pub struct World {
    pub server: Server,
    pub addr: SocketAddr,
    pub dir: PathBuf,
    pub store: Store,
    pub ada: Session,
    pub project: ProjectId,
}

pub async fn world() -> Option<World> {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let Some(pool) = pdm_testing::database(tmp).await else {
        eprintln!("skipped: no Postgres for the tests (see pdm-testing)");
        return None;
    };
    let addr = pdm_testing::serve(pool).await;
    let server = Server::parse(&format!("http://{addr}")).unwrap();
    assert!(!http::hello(&server).await.unwrap().set_up);
    let ada = http::setup(
        &server,
        &Setup {
            org_name: "Workshop".into(),
            email: "ada@example.com".into(),
            name: "Ada".into(),
            password: PASSWORD.into(),
            device_name: "Ada's laptop".into(),
            store_location: String::new(),
            secret: None,
        },
    )
    .await
    .unwrap();
    let project = http::call::<AddProject>(
        &server,
        &ada.token,
        &NewProject {
            name: "Bracket".into(),
        },
    )
    .await
    .unwrap()
    .id;
    let dir = tmp.join(format!("pdm-client-{}", uuid::Uuid::now_v7()));
    let store = Store::create(dir.join("store"), ada.me.org.store).unwrap();
    Some(World {
        server,
        addr,
        dir,
        store,
        ada,
        project,
    })
}

impl World {
    /// Someone in the project as a viewer, signed in on their computer.
    pub async fn person(&self, name: &str) -> Session {
        self.person_as(name, Role::Viewer).await
    }

    /// Someone in the project as `role`, signed in on their computer.
    pub async fn person_as(&self, name: &str, role: Role) -> Session {
        let email = format!("{}@example.com", name.to_lowercase());
        let user = http::call::<AddUser>(
            &self.server,
            &self.ada.token,
            &NewUser {
                email: email.clone(),
                name: name.into(),
                password: PASSWORD.into(),
                admin: false,
            },
        )
        .await
        .unwrap();
        http::call::<SetRoleMethod>(
            &self.server,
            &self.ada.token,
            &SetRole {
                project: self.project,
                user: user.id,
                role,
            },
        )
        .await
        .unwrap();
        http::sign_in(
            &self.server,
            &SignIn {
                email,
                password: PASSWORD.into(),
                device_name: format!("{name}'s computer"),
            },
        )
        .await
        .unwrap()
    }

    pub fn config(&self, s: &Session, cache: &str, server: &Server) -> Config {
        Config {
            server: server.clone(),
            shared_cache: false,
            token: s.token.clone(),
            store: self.store.layout().root().to_path_buf(),
            cache: self.dir.join(cache),
            me: None,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    /// `s`'s client, its cache `cache`, connected.
    pub async fn client(&self, s: &Session, cache: &str) -> Client {
        let c = Client::connect(self.config(s, cache, &self.server))
            .await
            .unwrap();
        hear(&c, |n| matches!(n, Notice::Online { .. })).await;
        c
    }

    /// A part in the store and on the server, made by Ada: its id and
    /// first version.
    pub async fn item(
        &self,
        title: &str,
        bytes: &[u8],
        references: Vec<Reference>,
    ) -> (ItemId, VersionId) {
        self.item_as(title, bytes, references, VersionId::new())
            .await
    }

    pub async fn item_as(
        &self,
        title: &str,
        bytes: &[u8],
        references: Vec<Reference>,
        version: VersionId,
    ) -> (ItemId, VersionId) {
        let item = ItemId::new();
        let src = self.dir.join(format!("made-{}", uuid::Uuid::now_v7()));
        fs::write(&src, bytes).unwrap();
        let file = self.store.put(item, version, &src).unwrap();
        http::call::<AddItem>(
            &self.server,
            &self.ada.token,
            &NewItem {
                id: item,
                project: self.project,
                kind: if references.is_empty() {
                    ItemKind::Part
                } else {
                    ItemKind::Assembly
                },
                branch: BranchId::new(),
                branch_name: "first".into(),
                copied_from: None,
                uid: None,
                first: Commit {
                    merged: None,
                    version,
                    parent: None,
                    file,
                    manifest: Manifest {
                        title: title.into(),
                        part_number: Some(unique_number()),
                        references,
                        ..Default::default()
                    },
                    message: String::new(),
                    keep_lock: false,
                },
            },
        )
        .await
        .unwrap();
        (item, version)
    }

    /// Overwrites a version's file in the store, as a user could by hand.
    pub fn spoil(&self, item: ItemId, version: VersionId, bytes: &[u8]) {
        let p = self.store.layout().file(item, version);
        files::writable(&p).unwrap();
        fs::write(&p, bytes).unwrap();
    }
}

/// The next notice that `want`, within [`WAIT`].
pub async fn hear(c: &Client, want: impl Fn(&Notice) -> bool) -> Notice {
    let found = tokio::time::timeout(WAIT, async {
        loop {
            match c.next().await {
                Some(n) if want(&n) => return n,
                Some(_) => {}
                None => panic!("the connection ended"),
            }
        }
    })
    .await;
    found.unwrap_or_else(|_| panic!("not heard in {} s", WAIT.as_secs()))
}

pub fn is_event(n: &Notice, want: impl Fn(&Event) -> bool) -> bool {
    matches!(n, Notice::Event(h) if want(&h.event))
}

/// A part number no other item has: an Add and every commit are refused
/// without one (PROTOCOL 20), and with one another item holds.
pub fn unique_number() -> String {
    // in eight letters no test searches for: a search for "6061" or "brack"
    // never finds it
    const LETTERS: &[u8; 8] = b"fjqvwxyz";
    let mut n = uuid::Uuid::now_v7().as_u128();
    let mut s = String::from("PN-");
    for _ in 0..43 {
        s.push(LETTERS[(n & 7) as usize] as char);
        n >>= 3;
    }
    s
}
