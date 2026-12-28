//! A PDM server for scripts and the visual tests
//! (`debug.pdm_server {"dir"}`, harness builds): a throwaway Postgres
//! (`pdm-testing`), the server on a local port of the directory's,
//! an organisation with made-up people and projects (as `pdm-dev`'s),
//! an empty store, and the app set to use them, signed out. Every person's password is
//! `pdm`; the admin is Mitch Kennedy.

use crate::app_state::AppState;
use serde_json::Value;
use std::path::PathBuf;

impl AppState {
    pub(crate) fn harness_pdm(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let dir = args
            .get("dir")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("cad-pdm"));
        let (url, store) = start(&dir).map_err(cad_words::Text::verbatim)?;
        // a server only: the script types its address as a person would
        if args.get("bare").and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        for (k, v) in [
            ("pdm.server", Value::String(url)),
            ("pdm.store", Value::String(store.display().to_string())),
            (
                "pdm.cache",
                Value::String(dir.join("cache").display().to_string()),
            ),
            ("pdm.enabled", Value::Bool(true)),
        ] {
            self.run_result("settings.set", serde_json::json!({ "key": k, "value": v }))?;
        }
        Ok(())
    }
}

/// A port of the directory's own (FNV-1a of its name), so Settings shows
/// the same address on every run, whatever else this computer runs.
#[cfg(feature = "harness")]
fn port_of(dir: &std::path::Path) -> u16 {
    dir.file_name()
        .map(|n| {
            n.to_string_lossy().bytes().fold(0x811c_9dc5u32, |h, b| {
                (h ^ b as u32).wrapping_mul(0x0100_0193)
            })
        })
        .map_or(0, |h| 41_000 + (h % 8_000) as u16)
}

impl AppState {
    /// `debug.pdm_no_start {"fail"?}` (scripts): the PDM's next start
    /// fails as its runtime refusing would (`"fail": false` lets it start
    /// again), to look at the switch falling back.
    pub(crate) fn harness_no_start(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.pdm.debug_no_start = args.get("fail").and_then(Value::as_bool).unwrap_or(true);
        Ok(())
    }

    /// `debug.pdm_silent {"port"}` (scripts): something listens at
    /// `127.0.0.1:<port>` and never answers, as a server that hangs, for
    /// as long as the app runs: the connection is made (the system takes
    /// it before anyone accepts), the request is never read. Sign In and
    /// Check wait on it as on a NAS that is there and says nothing, so a
    /// script sees them refuse within hello's seconds and can Cancel.
    pub(crate) fn harness_silent(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let port = args
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .ok_or(cad_words::Text::verbatim("debug.pdm_silent needs a port"))?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| cad_words::Text::verbatim(format!("127.0.0.1:{port}: {e}")))?;
        self.pdm.debug_silent.push(listener);
        Ok(())
    }

    /// `debug.fresh_dir {"dir"}`: a scratch folder emptied for a script
    /// (made anew each run). Only under the
    /// system's temporary folder or `/tmp`.
    pub(crate) fn harness_fresh_dir(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let dir = args
            .get("dir")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or(cad_words::Text::verbatim("debug.fresh_dir needs a dir"))?;
        if !crate::files::is_scratch(&crate::files::absolute(dir.clone())) {
            return Err(cad_words::Text::verbatim(format!(
                "{} is not a scratch folder",
                dir.display()
            )));
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

#[cfg(feature = "harness")]
fn start(dir: &std::path::Path) -> Result<(String, PathBuf), String> {
    use crate::pdm_link::{Server, http};
    use pdm_protocol::methods::{AddProject, AddUser, SetRole as SetRoleMethod};
    use pdm_protocol::*;
    const PASSWORD: &str = "pdm-password";
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // lives as long as the app: the server runs on it
    let rt: &'static tokio::runtime::Runtime = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?,
    ));
    let pool = rt
        .block_on(pdm_testing::database(&dir.join("pg")))
        .ok_or("No Postgres here for a PDM server (pdm-testing)")?;
    let port = port_of(dir);
    let addr = rt.block_on(pdm_testing::serve_on(pool, port));
    let url = format!("http://{addr}");
    let server = Server::parse(&url).map_err(|e| e.to_string())?;
    let store = dir.join("store");
    rt.block_on(async {
        let admin = http::setup(
            &server,
            &Setup {
                org_name: "Acme Engineering".into(),
                email: "mitch.kennedy@acme.example".into(),
                name: "Mitch Kennedy".into(),
                password: PASSWORD.into(),
                device_name: format!("{} (scripted)", cad_brand::APP),
                store_location: store.display().to_string(),
                secret: None,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        let t = admin.token.clone();
        let mut projects = Vec::new();
        for name in ["Pump Line", "Conveyor", "Test Rig"] {
            let p = http::call::<AddProject>(&server, &t, &NewProject { name: name.into() })
                .await
                .map_err(|e| e.to_string())?;
            projects.push(p.id);
        }
        let people: [(&str, &[(usize, Role)]); 7] = [
            ("Leo Hughes", &[(0, Role::Editor), (1, Role::Editor)]),
            ("Chloe Sullivan", &[(0, Role::Editor)]),
            (
                "Rebecca Thompson",
                &[
                    (0, Role::Approver),
                    (1, Role::Approver),
                    (2, Role::Approver),
                ],
            ),
            ("Jack Fletcher", &[(0, Role::Editor), (2, Role::Editor)]),
            ("Kylie Watson", &[(0, Role::Approver), (1, Role::Approver)]),
            ("Brodie Clarke", &[(1, Role::Editor)]),
            ("Shannon Wright", &[(0, Role::Viewer)]),
        ];
        for (name, roles) in people {
            let email = format!("{}@acme.example", name.to_lowercase().replace(' ', "."));
            let user = http::call::<AddUser>(
                &server,
                &t,
                &NewUser {
                    email,
                    name: name.into(),
                    password: PASSWORD.into(),
                    admin: false,
                },
            )
            .await
            .map_err(|e| e.to_string())?;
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
                .map_err(|e| e.to_string())?;
            }
        }
        pdm_client::store::Store::create(&store, admin.me.org.store).map_err(|e| e.to_string())?;
        Ok::<_, String>(())
    })?;
    Ok((url, store))
}

#[cfg(not(feature = "harness"))]
fn start(_dir: &std::path::Path) -> Result<(String, PathBuf), String> {
    Err("A PDM server of its own needs a harness build".into())
}
