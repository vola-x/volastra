//! What comes over the network: the list, and a release's file. Addresses
//! are https alone, but for this computer's own in a debug build. A request
//! says the app's name and nothing else: not its version, the computer or
//! the person.

use crate::list::{self, LARGEST};
use crate::{File, List, Result, Source, Why};
use http_body_util::{BodyExt, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode, Uri, header};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long an answer may take to begin, and then to go on: a connection
/// lost without a word would hold a download for good.
const PATIENCE: Duration = Duration::from_secs(30);

/// How many times one address may send on to another. GitHub sends a file's
/// address on once, to the host that has it.
const HOPS: usize = 5;

/// Set to stop a download; what came is kept.
pub type Stop = Arc<AtomicBool>;

type Https = hyper_rustls::HttpsConnector<HttpConnector>;

#[derive(Clone)]
pub struct Http {
    client: Client<Https, Empty<Bytes>>,
}

impl Default for Http {
    fn default() -> Http {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        // the provider's default versions always build with its own suites:
        // an invariant of rustls, not the input (as pdm_client::tls)
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("ring's defaults are a valid configuration")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_connect_timeout(Some(PATIENCE));
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            // which addresses may be plain is `allowed`'s to say
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        Http {
            client: Client::builder(TokioExecutor::new()).build(https),
        }
    }
}

/// Whether `address` is this computer's own.
pub fn on_this_computer(address: &str) -> bool {
    address.parse::<Uri>().is_ok_and(|u| local(&u))
}

fn local(uri: &Uri) -> bool {
    matches!(uri.host(), Some("127.0.0.1" | "[::1]" | "localhost"))
}

/// Whether a file may be taken from `uri`.
fn allowed(uri: &Uri) -> bool {
    match uri.scheme_str() {
        Some("https") => uri.host().is_some(),
        Some("http") => cfg!(debug_assertions) && local(uri),
        _ => false,
    }
}

fn host(uri: &Uri) -> String {
    uri.host().unwrap_or_default().to_owned()
}

/// `to`, as an answer from `at` sends on to it: an address, or a path on
/// the same host.
fn sent_on(at: &Uri, to: &str) -> Option<Uri> {
    if to.starts_with('/') && !to.starts_with("//") {
        let mut parts = at.clone().into_parts();
        parts.path_and_query = Some(to.parse().ok()?);
        return Uri::from_parts(parts).ok();
    }
    to.parse().ok()
}

impl Http {
    /// `url`'s answer, from byte `from` on where that is asked, and the host
    /// that gave it.
    async fn get(&self, url: &str, from: Option<u64>) -> Result<(Response<Incoming>, String)> {
        let not_one = || Why::Address(url.to_owned());
        let mut uri: Uri = url.parse().map_err(|_| not_one())?;
        for _ in 0..=HOPS {
            if !allowed(&uri) {
                return Err(Why::Address(uri.to_string()));
            }
            let host = host(&uri);
            let mut req = Request::get(uri.clone())
                .header(header::USER_AGENT, cad_brand::APP)
                // what is counted and hashed is the file as it is
                .header(header::ACCEPT_ENCODING, "identity");
            if let Some(n) = from {
                req = req.header(header::RANGE, format!("bytes={n}-"));
            }
            let req = req.body(Empty::new()).map_err(|_| not_one())?;
            let offline = |why: String| Why::Offline {
                host: host.clone(),
                why,
            };
            let resp = tokio::time::timeout(PATIENCE, self.client.request(req))
                .await
                .map_err(|_| offline("no answer in time".into()))?
                .map_err(|e| offline(e.to_string()))?;
            if !resp.status().is_redirection() {
                return Ok((resp, host));
            }
            uri = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .and_then(|l| sent_on(&uri, l))
                .ok_or_else(not_one)?;
        }
        Err(not_one())
    }

    /// The whole of a small file, refused past `limit` bytes.
    async fn small(&self, url: &str, limit: u64) -> Result<Vec<u8>> {
        let (resp, host) = self.get(url, None).await?;
        if resp.status() != StatusCode::OK {
            return Err(Why::Refused {
                host,
                status: resp.status().as_u16(),
            });
        }
        let mut body = resp.into_body();
        let mut out = Vec::new();
        while let Some(bytes) = next(&mut body).await.map_err(|why| Why::Offline {
            host: host.clone(),
            why,
        })? {
            if (out.len() + bytes.len()) as u64 > limit {
                return Err(Why::BadList(format!("longer than {limit} bytes")));
            }
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    /// The list at `source`, checked; `seen` is the highest serial read
    /// before ([`List::serial`]).
    pub async fn list(&self, source: &Source, seen: u64) -> Result<List> {
        let bytes = self.small(&source.address, LARGEST).await?;
        let signature = if source.keys.is_empty() {
            None
        } else {
            Some(self.small(&format!("{}.sig", source.address), 1024).await?)
        };
        List::read(&bytes, signature.as_deref(), &source.keys, seen)
    }

    /// `file`, downloaded to `to` and checked, `moved` told how many bytes
    /// are there as they come. It is written beside `to` with `.part` after
    /// its name, kept when the download stops halfway and carried on from
    /// the next time; `to` is there only once the file is whole and is the
    /// one the list names. One there already is checked and used.
    pub async fn download(
        &self,
        file: &File,
        to: &Path,
        stop: &Stop,
        mut moved: impl FnMut(u64),
    ) -> Result<()> {
        let want = list::unhex(&file.sha256)
            .ok_or_else(|| Why::BadList("a file's sha256 is not 64 hex digits".into()))?;
        if to.is_file() {
            let (_, had, n) = hashed(to).await?;
            if n == file.size && had == want {
                moved(n);
                return Ok(());
            }
            std::fs::remove_file(to).map_err(Why::io(to.display()))?;
        }
        let part = part_of(to);
        let (mut hash, mut had) = match std::fs::metadata(&part) {
            Ok(m) if m.is_file() && m.len() <= file.size => {
                let (hash, _, n) = hashed(&part).await?;
                (hash, n)
            }
            _ => (Sha256::new(), 0),
        };
        if had < file.size {
            let (resp, host) = self.get(&file.url, (had > 0).then_some(had)).await?;
            match resp.status() {
                // from where it stopped, when it says so itself
                StatusCode::PARTIAL_CONTENT if had > 0 && starts_at(&resp) == Some(had) => {}
                // the whole of it: begun again
                StatusCode::OK => (hash, had) = (Sha256::new(), 0),
                status => {
                    // what is kept may be what it cannot carry on from
                    let _ = std::fs::remove_file(&part);
                    return Err(Why::Refused {
                        host,
                        status: status.as_u16(),
                    });
                }
            }
            let shown = part.display().to_string();
            let mut out = std::fs::OpenOptions::new()
                .create(true)
                .append(had > 0)
                .write(true)
                .truncate(had == 0)
                .open(&part)
                .map_err(Why::io(&shown))?;
            moved(had);
            let mut body = resp.into_body();
            while had < file.size {
                if stop.load(Ordering::Relaxed) {
                    return Err(Why::Stopped);
                }
                let Ok(Some(bytes)) = next(&mut body).await else {
                    return Err(Why::CutOff {
                        had,
                        size: file.size,
                    });
                };
                had += bytes.len() as u64;
                if had > file.size {
                    break;
                }
                out.write_all(&bytes).map_err(Why::io(&shown))?;
                hash.update(&bytes);
                moved(had);
            }
            out.sync_all().map_err(Why::io(&shown))?;
        }
        if had != file.size || <[u8; 32]>::from(hash.finalize()) != want {
            // nothing to carry on from: every byte of it is in doubt
            let _ = std::fs::remove_file(&part);
            return Err(Why::NotOurs("the download"));
        }
        std::fs::rename(&part, to).map_err(Why::io(to.display()))
    }
}

/// The next bytes of an answer; none at its end.
async fn next(body: &mut Incoming) -> Result<Option<Bytes>, String> {
    loop {
        let frame = tokio::time::timeout(PATIENCE, body.frame())
            .await
            .map_err(|_| "no answer in time".to_owned())?;
        match frame {
            None => return Ok(None),
            Some(Err(e)) => return Err(e.to_string()),
            // trailers are passed over
            Some(Ok(f)) => {
                if let Ok(bytes) = f.into_data() {
                    return Ok(Some(bytes));
                }
            }
        }
    }
}

/// Where a partial answer says it starts (`content-range: bytes 100-199/200`).
fn starts_at(resp: &Response<Incoming>) -> Option<u64> {
    let range = resp.headers().get(header::CONTENT_RANGE)?.to_str().ok()?;
    range
        .strip_prefix("bytes ")?
        .split_once('-')?
        .0
        .parse()
        .ok()
}

fn part_of(to: &Path) -> PathBuf {
    let mut name = to.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// A file's hash, to go on with and as it stands, and how long it is; read
/// on a thread of its own, as it may be hundreds of megabytes.
async fn hashed(path: &Path) -> Result<(Sha256, [u8; 32], u64)> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let shown = path.display().to_string();
        let mut f = std::fs::File::open(&path).map_err(Why::io(&shown))?;
        let (mut hash, mut n) = (Sha256::new(), 0);
        let mut buf = vec![0u8; 1 << 20];
        loop {
            match f.read(&mut buf).map_err(Why::io(&shown))? {
                0 => break,
                k => {
                    hash.update(&buf[..k]);
                    n += k as u64;
                }
            }
        }
        let whole = hash.clone().finalize().into();
        Ok((hash, whole, n))
    })
    .await
    .unwrap_or_else(|_| Err(Why::Stopped))
}

/// Whether the file at `path` is still the one the list names: asked again
/// just before it is installed, which may be days after it came.
pub async fn still(path: &Path, file: &File) -> Result<bool> {
    let (_, had, n) = hashed(path).await?;
    Ok(n == file.size && list::unhex(&file.sha256) == Some(had))
}
