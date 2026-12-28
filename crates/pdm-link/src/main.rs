//! Imbrex Link's program: the client, run beside the app. The app starts
//! it, sends it requests over its standard input, one JSON line each
//! (`pdm_client::local`), and reads its answers, notices and transfers on
//! its standard output. Its standard error is its log. It ends when its
//! standard input closes: the app is gone, or has let it go.
//!
//! It holds what the client holds: the connection to the server, the
//! transfers, and this computer's cache and its lock. A program started for
//! one request with no connection (signing in, joining, a store's folder)
//! answers it and ends as the app closes its input. The app speaks to the
//! server only through it, so an app never needs to know a newer server's
//! protocol: only Imbrex Link does.

use pdm_client::cache::Cache;
use pdm_client::local::{Connected, FromLink, Hello, LOCAL, Request, ToLink};
use pdm_client::store::Store;
use pdm_client::{Client, Error, LINK_VERSION, Stop, http};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{OnceCell, mpsc};

type Out = mpsc::UnboundedSender<FromLink>;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Stderr)
        .init();
    let (out, mut said) = mpsc::unbounded_channel::<FromLink>();
    // one writer, so lines never interleave
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(m) = said.recv().await {
            let Ok(mut line) = serde_json::to_vec(&m) else {
                continue;
            };
            line.push(b'\n');
            if stdout.write_all(&line).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    });
    let client: Arc<OnceCell<Arc<Client>>> = Arc::new(OnceCell::new());
    // the requests not answered yet, each with what stops its download
    let asked: Arc<Mutex<HashMap<u64, Stop>>> = Arc::default();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        // read as JSON first, so a request that does not read is still
        // answered by its number: the app never waits for it
        let msg = match serde_json::from_str::<Value>(&line) {
            Ok(v) => match serde_json::from_value::<ToLink>(v.clone()) {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("a request that does not read: {e}");
                    if let Some(id) = v.get("id").and_then(Value::as_u64) {
                        let _ = out.send(FromLink::Reply {
                            id,
                            ok: None,
                            err: Some(
                                (&Error::Protocol(format!(
                                    "{} {LINK_VERSION} does not recognise that request: {e}",
                                    cad_brand::LINK
                                )))
                                    .into(),
                            ),
                        });
                    }
                    continue;
                }
            },
            Err(e) => {
                log::warn!("a line that is not JSON: {e}");
                continue;
            }
        };
        // heard here, in the order the app sent them, so never before the
        // request it is of
        if let Request::Stop { of } = msg.request {
            if let Some(stop) = asked.lock().expect("the requests").get(&of) {
                stop.stop();
            }
            continue;
        }
        let stop = Stop::default();
        asked
            .lock()
            .expect("the requests")
            .insert(msg.id, stop.clone());
        let (out, client, asked) = (out.clone(), client.clone(), asked.clone());
        // each request on its own: a long download never holds a lock taken
        tokio::spawn(async move {
            let id = msg.id;
            let reply = match answer(msg.request, &client, &out, &stop).await {
                Ok(v) => FromLink::Reply {
                    id,
                    ok: Some(v),
                    err: None,
                },
                Err(e) => FromLink::Reply {
                    id,
                    ok: None,
                    err: Some((&e).into()),
                },
            };
            asked.lock().expect("the requests").remove(&id);
            let _ = out.send(reply);
        });
    }
    // the app is gone (it quit, crashed or let this go): what was asked
    // goes with the process, and the cache's lock with it. The pumps hold
    // the client and their senders while the server is quiet, so waiting
    // for them would keep this running and the cache locked for the next
    // app (the branch's review).
    drop(out);
    let _ = tokio::time::timeout(std::time::Duration::from_millis(200), writer).await;
    std::process::exit(0);
}

fn value<T: serde::Serialize>(v: T) -> Result<Value, Error> {
    serde_json::to_value(v).map_err(|e| Error::Protocol(e.to_string()))
}

/// Work on files (a store's folder on a NAS can be slow to answer) off the
/// threads that answer requests.
async fn blocking<T: serde::Serialize + Send + 'static>(
    f: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<Value, Error> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Protocol(format!("{} failed: {e}", cad_brand::LINK)))
        .and_then(|r| r)
        .and_then(value)
}

async fn answer(
    request: Request,
    client: &OnceCell<Arc<Client>>,
    out: &Out,
    stop: &Stop,
) -> Result<Value, Error> {
    let signed_in = || {
        client
            .get()
            .cloned()
            .ok_or_else(|| Error::Offline("not signed in yet".into()))
    };
    match request {
        Request::Hello { local, link } => {
            if local != LOCAL {
                log::warn!(
                    "the app speaks local protocol {local} ({} {link}); this is {LOCAL}",
                    cad_brand::LINK
                );
            }
            value(Hello {
                local: LOCAL,
                link: LINK_VERSION.to_owned(),
            })
        }
        Request::Connect { cfg } => {
            let c = Arc::new(Client::connect(*cfg).await?);
            if client.set(c.clone()).is_err() {
                return Err(Error::Protocol("already signed in".into()));
            }
            pump(c.clone(), out.clone());
            value(Connected {
                me: c.me().clone(),
                online: c.is_online(),
            })
        }
        Request::Call { method, params } => signed_in()?.call_named(&method, params).await,
        // heard as it came (`main`)
        Request::Stop { .. } => value(()),
        Request::Open { item, version } => {
            value(signed_in()?.open_until(item, version, stop).await?)
        }
        Request::Follow { item, line } => value(signed_in()?.follow_until(item, line, stop).await?),
        Request::AddItem { new } => value(signed_in()?.add_item(*new).await?),
        Request::StartBranch { item, from, name } => {
            value(signed_in()?.start_branch(item, from, &name).await?)
        }
        Request::Lock { item, branch } => value(signed_in()?.lock(item, branch).await?),
        Request::CatchUp { item, branch } => value(signed_in()?.catch_up(item, branch).await?),
        Request::FetchHead { item, branch } => value(signed_in()?.fetch_head(item, branch).await?),
        Request::Unlock {
            item,
            branch,
            discard,
        } => value(signed_in()?.unlock(item, branch, discard).await?),
        Request::DeleteBranch {
            item,
            branch,
            discard,
        } => value(signed_in()?.delete_branch(item, branch, discard).await?),
        Request::UnlockReleased { item, version } => {
            value(signed_in()?.unlock_released(item, version).await?)
        }
        Request::HasWork { item, branch } => value(signed_in()?.has_work(item, branch).await?),
        Request::Commit { item, branch, work } => {
            value(signed_in()?.commit(item, branch, *work).await?)
        }
        Request::FetchPictures { versions } => value(signed_in()?.fetch_pictures(versions).await?),
        Request::WorkedOn { item } => value(signed_in()?.cache().worked_on(item)),
        Request::Heads => value(signed_in()?.cache().heads()),
        Request::FilePath { item, version } => {
            value(signed_in()?.cache().layout().file(item, version))
        }
        Request::ForgetDownloads => value(signed_in()?.cache().forget_downloads()),
        Request::PutOutput {
            item,
            version,
            name,
            src,
            unrecorded,
        } => value(
            signed_in()?
                .put_output(item, version, &name, &src, unrecorded)
                .await?,
        ),
        Request::OutputInStore {
            item,
            version,
            name,
        } => value(signed_in()?.output_in_store(item, version, &name).await?),
        Request::SaveOutput {
            item,
            version,
            file,
            dst,
        } => value(signed_in()?.save_output(item, version, &file, &dst).await?),
        Request::OpenReleased {
            release,
            item,
            version,
        } => value(signed_in()?.open_released(&release, item, version).await?),
        Request::ReadBeside {
            item,
            version,
            name,
            file,
        } => value(
            signed_in()?
                .read_beside(item, version, &name, &file)
                .await?,
        ),

        // with no connection
        Request::Setup { server, setup } => value(http::setup(&server, &setup).await?),
        Request::SignIn { server, sign_in } => value(http::sign_in(&server, &sign_in).await?),
        Request::Join { server, join } => value(http::join(&server, &join).await?),
        Request::JoinPeek { server, code } => value(http::join_peek(&server, &code).await?),
        Request::CallAs {
            server,
            token,
            method,
            params,
        } => http::call_named(&server, &token, &method, params).await,
        Request::StoreReachable { root, store } => {
            blocking(move || Store::open(root, store).map(|s| s.reachable())).await
        }
        Request::ForgetDownloadsAt { root, store } => {
            blocking(move || Cache::open(root, store).map(|c| c.forget_downloads())).await
        }
    }
}

/// Sends the client's notices and its transfers as they come, until the
/// connection ends.
fn pump(c: Arc<Client>, out: Out) {
    let (c2, out2) = (c.clone(), out.clone());
    tokio::spawn(async move {
        while let Some(notice) = c2.next().await {
            if out2.send(FromLink::Notice { notice }).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut rx = c.transfers();
        while rx.changed().await.is_ok() {
            let transfers = rx.borrow().clone();
            if out.send(FromLink::Transfers { transfers }).is_err() {
                break;
            }
        }
    });
}
