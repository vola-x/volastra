//! A PDM server to try the app on, by hand or from the harness:
//! a throwaway Postgres in the
//! target folder, the server on `127.0.0.1:7341`, an organisation with
//! made-up people and projects, and an empty store folder. Not for use:
//! everything goes when it stops (Ctrl-C).
//!
//! ```sh
//! cargo run -p pdm-client --example pdm-dev -- [--listen 127.0.0.1:7341] [--dir target/pdm-dev]
//! ```
//!
//! Its people and their passwords are written to `<dir>/people.json`.

use pdm_client::store::Store;
use pdm_client::{Server, http};
use pdm_protocol::methods::{AddProject, AddUser, SetRole as SetRoleMethod};
use pdm_protocol::*;
use std::path::PathBuf;

/// Every made-up person's password.
const PASSWORD: &str = "pdm-password";

#[tokio::main]
async fn main() {
    let mut listen = "127.0.0.1:7341".to_owned();
    let mut dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/pdm-dev"));
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--listen" => listen = args.next().expect("--listen host:port"),
            "--dir" => dir = PathBuf::from(args.next().expect("--dir path")),
            other => panic!("unknown argument {other}"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tmp = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/tmp"));
    std::fs::create_dir_all(&tmp).unwrap();
    let pool = pdm_testing::database(&tmp)
        .await
        .expect("a Postgres to run on (see pdm-testing)");
    let router = pdm_server::app(pool).await.expect("the server starts");
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .unwrap_or_else(|e| panic!("{listen}: {e}"));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let server = Server::parse(&format!("http://{listen}")).unwrap();
    let store = dir.join("store");

    // the organisation and its admin
    let admin = http::setup(
        &server,
        &Setup {
            org_name: "Acme Engineering".into(),
            email: "mitch.kennedy@acme.example".into(),
            name: "Mitch Kennedy".into(),
            password: PASSWORD.into(),
            device_name: "pdm-dev".into(),
            store_location: store.display().to_string(),
            // this server takes no setup secret
            secret: None,
        },
    )
    .await
    .unwrap();
    let t = admin.token.clone();
    let mut projects = Vec::new();
    for name in ["Pump Line", "Conveyor", "Test Rig"] {
        let p = http::call::<AddProject>(&server, &t, &NewProject { name: name.into() })
            .await
            .unwrap();
        projects.push(p.id);
    }
    // made-up people, a role in each project they work in
    let people = [
        ("Leo Hughes", &[(0, Role::Editor), (1, Role::Editor)][..]),
        ("Chloe Sullivan", &[(0, Role::Editor)][..]),
        (
            "Rebecca Thompson",
            &[
                (0, Role::Approver),
                (1, Role::Approver),
                (2, Role::Approver),
            ][..],
        ),
        ("Jack Fletcher", &[(0, Role::Editor), (2, Role::Editor)][..]),
        (
            "Kylie Watson",
            &[(0, Role::Approver), (1, Role::Approver)][..],
        ),
        ("Brodie Clarke", &[(1, Role::Editor)][..]),
        ("Shannon Wright", &[(0, Role::Viewer)][..]),
    ];
    let mut written = vec![serde_json::json!({
        "name": "Mitch Kennedy", "email": "mitch.kennedy@acme.example", "admin": true,
    })];
    for (name, roles) in people {
        let email = format!("{}@acme.example", name.to_lowercase().replace(' ', "."));
        let user = http::call::<AddUser>(
            &server,
            &t,
            &NewUser {
                email: email.clone(),
                name: name.into(),
                password: PASSWORD.into(),
                admin: false,
            },
        )
        .await
        .unwrap();
        for &(p, role) in roles {
            http::call::<SetRoleMethod>(
                &server,
                &t,
                &SetRole {
                    project: projects[p],
                    user: user.id,
                    role,
                },
            )
            .await
            .unwrap();
        }
        written.push(serde_json::json!({ "name": name, "email": email }));
    }
    Store::create(&store, admin.me.org.store).unwrap();
    let about = serde_json::json!({
        "server": format!("http://{listen}"),
        "store": store,
        "password": PASSWORD,
        "people": written,
    });
    std::fs::write(
        dir.join("people.json"),
        serde_json::to_string_pretty(&about).unwrap(),
    )
    .unwrap();
    println!(
        "pdm-dev: http://{listen}, store {}, people in {}",
        store.display(),
        dir.join("people.json").display()
    );
    tokio::signal::ctrl_c().await.unwrap();
}
