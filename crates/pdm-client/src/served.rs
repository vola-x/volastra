//! A served store's transfers: files fetched
//! from and sent to an S3 bucket by the URLs the server signs, never through
//! the server.
//!
//! - **Fetching.** A file over [`RANGED_FROM`] committed with its pieces'
//!   hashes comes in ranges of its pieces, [`STREAMS`] requests at a time
//!   across every file of an open. Each piece is checked as it lands and
//!   written at its place in a `.part` file, and the pieces held are noted
//!   beside it, so a fetch that stops (the app quit, the network gone)
//!   resumes from them. A smaller file, or one committed without pieces,
//!   comes whole, hashed as it streams. Either way the whole file is checked
//!   against its [`FileRef`] before the cache takes it.
//! - **Sending.** A file goes in one PUT, or in the parts the server's
//!   upload names, the same pieces, each sent again if it fails.
//! - A URL past its time (403) is asked for again; a busy store (503) is
//!   waited on and tried again.
//!
//! TLS guards each transfer already: the hashes catch a bad object, a wrong
//! range, and a part-file left by a crash.

use crate::transfer::{Handle, Piece, STREAMS};
use crate::{Error, Result};
use cad_words::pdm_client::served as words;
use futures::StreamExt;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Body, Bytes, Frame, SizeHint};
use hyper::{Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use pdm_protocol::methods::{FileUrl, Upload, UploadedFile};
use pdm_protocol::{Chunks, FileRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::Semaphore;

/// A file bigger than this is fetched in ranges and sent in parts: the
/// server's `WHOLE_UP_TO`.
pub const RANGED_FROM: u64 = 16 << 20;
/// Each piece: the server's `PART`.
pub const PIECE: u64 = 8 << 20;
/// Tries of one request before the transfer gives up.
const TRIES: u32 = 4;

type Https = hyper_rustls::HttpsConnector<HttpConnector>;

/// The bucket's client: connections kept alive, at most [`STREAMS`]
/// requests at once however many files move.
#[derive(Clone)]
pub struct Http {
    client: Client<Https, BoxBody<Bytes, Infallible>>,
    streams: Arc<Semaphore>,
}

impl Default for Http {
    fn default() -> Http {
        // the socket's own buffer kept to a size: what an upload counts as
        // gone (`Counted`) is what the socket took, so eight connections
        // with the system's growing buffers counted many megabytes the link
        // had not sent, its rate at first many times the link's and its end
        // standing still; one this size still fills a connection 100 ms away
        // at 10 MB/s
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_send_buffer_size(Some(SOCKET_BUFFER));
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config((*crate::tls::config()).clone())
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        Http {
            // a small buffer of hyper's own: what an upload counts as gone
            // runs at most this far ahead of the connection (`Counted`)
            client: Client::builder(TokioExecutor::new())
                .pool_max_idle_per_host(STREAMS)
                .http1_max_buf_size(BUFFERED)
                .build(https),
            streams: Arc::new(Semaphore::new(STREAMS)),
        }
    }
}

/// How a request ended, when not with what was asked.
enum Failed {
    /// The URL is past its time: ask for another.
    Expired,
    /// The store has no such file.
    Missing,
    /// Try again shortly.
    Again(String),
    /// No use trying again.
    Fatal(Error),
}

fn io(what: impl Into<String>) -> impl FnOnce(std::io::Error) -> Error {
    Error::io(what)
}

impl Http {
    /// `url`'s bytes `range` (from, to inclusive), or the whole of it, each
    /// run of bytes told to `moved` as it comes.
    async fn get(
        &self,
        url: &str,
        range: Option<(u64, u64)>,
        moved: &mut (dyn FnMut(u64) + Send),
    ) -> Result<Bytes, Failed> {
        let _turn = self
            .streams
            .acquire()
            .await
            .map_err(|_| Failed::Again("stopping".into()))?;
        let mut req = Request::get(url);
        if let Some((from, to)) = range {
            req = req.header("range", format!("bytes={from}-{to}"));
        }
        let req = req
            .body(Full::new(Bytes::new()).boxed())
            .map_err(|e| Failed::Fatal(Error::Protocol(e.to_string())))?;
        let resp = self.send(req).await?;
        let status = resp.status();
        let mut body = resp.into_body();
        let mut got = Vec::new();
        while let Some(data) = next_data(&mut body).await? {
            got.extend_from_slice(&data);
            if status.is_success() {
                moved(data.len() as u64);
            }
        }
        check(status, &got)?;
        Ok(Bytes::from(got))
    }

    /// The whole of `url`, streamed into `out` and hashed as it comes, each
    /// run of bytes told to `moved`.
    async fn get_into(
        &self,
        url: &str,
        out: &mut File,
        moved: &mut (dyn FnMut(u64) + Send),
    ) -> Result<FileRef, Failed> {
        let _turn = self
            .streams
            .acquire()
            .await
            .map_err(|_| Failed::Again("stopping".into()))?;
        let req = Request::get(url)
            .body(Full::new(Bytes::new()).boxed())
            .map_err(|e| Failed::Fatal(Error::Protocol(e.to_string())))?;
        let resp = self.send(req).await?;
        let status = resp.status();
        let mut body = resp.into_body();
        if !status.is_success() {
            let mut said = Vec::new();
            while let Some(data) = next_data(&mut body).await? {
                said.extend_from_slice(&data);
            }
            check(status, &said)?;
        }
        let mut h = Sha256::new();
        let mut size = 0u64;
        while let Some(data) = next_data(&mut body).await? {
            h.update(&data);
            out.write_all(&data)
                .map_err(|e| Failed::Fatal(io(words::A_FETCHED_FILE_COULD_NOT_BE.text())(e)))?;
            size += data.len() as u64;
            moved(data.len() as u64);
        }
        out.sync_all()
            .map_err(|e| Failed::Fatal(io(words::A_FETCHED_FILE_COULD_NOT_BE.text())(e)))?;
        Ok(file_ref(h, size))
    }

    /// PUTs `body` to `url`, each slice told to `moved` as it goes;
    /// answers its ETag.
    async fn put(
        &self,
        url: &str,
        body: Bytes,
        moved: Arc<dyn Fn(u64) + Send + Sync>,
    ) -> Result<String, Failed> {
        let _turn = self
            .streams
            .acquire()
            .await
            .map_err(|_| Failed::Again("stopping".into()))?;
        let len = body.len();
        let req = Request::put(url)
            .header("content-length", len)
            .body(BoxBody::new(Counted { left: body, moved }))
            .map_err(|e| Failed::Fatal(Error::Protocol(e.to_string())))?;
        let resp = self.send(req).await?;
        let status = resp.status();
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let mut body = resp.into_body();
        let mut said = Vec::new();
        while let Some(data) = next_data(&mut body).await? {
            said.extend_from_slice(&data);
        }
        check(status, &said)?;
        Ok(etag)
    }

    async fn send(
        &self,
        req: Request<BoxBody<Bytes, Infallible>>,
    ) -> Result<hyper::Response<hyper::body::Incoming>, Failed> {
        tokio::time::timeout(Duration::from_secs(300), self.client.request(req))
            .await
            .map_err(|_| Failed::Again(words::NO_ANSWER_IN_TIME.text().into()))?
            .map_err(|e| Failed::Again(e.to_string()))
    }
}

/// How much of a part goes to the connection at once: small enough that
/// its progress moves smoothly on a slow link.
const SLICE: usize = 64 << 10;

/// The most hyper keeps of a connection's bytes before the socket takes
/// them (its default, about 400 KiB, eight streams at once, counted an
/// upload's progress seconds ahead on a slow link).
const BUFFERED: usize = 128 << 10;

/// A connection's socket's send buffer (`Http::default`).
const SOCKET_BUFFER: usize = 1 << 20;

/// A part's bytes as a request's body, handed to the connection a slice at
/// a time, each told to `moved` as it is taken to be sent: an upload's
/// progress moves as its bytes go, never only once its part is answered
/// (eight parts sharing a slow link all landed together every half minute,
/// the bar standing still between and its rate measured from the jumps).
struct Counted {
    left: Bytes,
    moved: Arc<dyn Fn(u64) + Send + Sync>,
}

impl Body for Counted {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<std::result::Result<Frame<Bytes>, Infallible>>> {
        if self.left.is_empty() {
            return Poll::Ready(None);
        }
        let n = self.left.len().min(SLICE);
        let slice = self.left.split_to(n);
        (self.moved)(n as u64);
        Poll::Ready(Some(Ok(Frame::data(slice))))
    }

    fn is_end_stream(&self) -> bool {
        self.left.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left.len() as u64)
    }
}

/// No byte for this long and a transfer counts as stalled, its stream let
/// go and tried again: a request can hang without failing.
const IDLE: Duration = Duration::from_secs(30);

/// The body's next run of bytes, none at its end; stalled past [`IDLE`], a
/// failure to try again.
async fn next_data(body: &mut hyper::body::Incoming) -> Result<Option<Bytes>, Failed> {
    loop {
        match tokio::time::timeout(IDLE, body.frame()).await {
            Err(_) => {
                return Err(Failed::Again(
                    words::THE_STORE_STOPPED_SENDING.text().into(),
                ));
            }
            Ok(None) => return Ok(None),
            Ok(Some(Err(e))) => return Err(Failed::Again(e.to_string())),
            Ok(Some(Ok(frame))) => {
                if let Ok(data) = frame.into_data() {
                    return Ok(Some(data));
                }
            }
        }
    }
}

/// How a status ends a request; what the store said is logged where it
/// refused, so a URL signed wrong reads as that, not as one expired.
fn check(status: StatusCode, said: &[u8]) -> Result<(), Failed> {
    // a file not there is often expected (a version committed without a
    // picture), said by the caller where it is not
    if !status.is_success() && status != StatusCode::NOT_FOUND {
        let text = String::from_utf8_lossy(&said[..said.len().min(400)]);
        log::info!("the store answered {status}: {text}");
    }
    match status {
        s if s.is_success() => Ok(()),
        StatusCode::FORBIDDEN => Err(Failed::Expired),
        StatusCode::SERVICE_UNAVAILABLE
        | StatusCode::TOO_MANY_REQUESTS
        | StatusCode::INTERNAL_SERVER_ERROR
        | StatusCode::BAD_GATEWAY
        | StatusCode::GATEWAY_TIMEOUT => Err(Failed::Again(
            words::the_store_answered_status(&status).to_string(),
        )),
        StatusCode::NOT_FOUND => Err(Failed::Missing),
        s => Err(Failed::Fatal(Error::Protocol(
            words::the_store_answered_s(&s).to_string(),
        ))),
    }
}

fn missing(what: &str) -> Error {
    Error::Protocol(words::the_store_has_no_what(what).to_string())
}

/// The wait before try `n` (1, 2 …): a second, then twice as long.
fn backoff(n: u32) -> Duration {
    Duration::from_millis(500 * (1 << n.min(6)))
}

fn file_ref(h: Sha256, size: u64) -> FileRef {
    FileRef {
        sha256: hex(&h.finalize()),
        size,
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Each piece's hash, for a file big enough to move in pieces; none for a
/// smaller one, which moves whole.
pub fn chunks_of(path: &Path) -> std::io::Result<Option<Chunks>> {
    let size = fs::metadata(path)?.len();
    if size <= RANGED_FROM {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; PIECE as usize];
    let mut out = Vec::new();
    loop {
        let mut n = 0;
        while n < buf.len() {
            let got = f.read(&mut buf[n..])?;
            if got == 0 {
                break;
            }
            n += got;
        }
        if n == 0 {
            break;
        }
        out.push(hex(&Sha256::digest(&buf[..n])));
        if n < buf.len() {
            break;
        }
    }
    Ok(Some(Chunks {
        size: PIECE,
        sha256: out,
    }))
}

/// The pieces a stopped fetch holds, kept beside its `.part` file.
#[derive(Serialize, Deserialize)]
struct Held {
    sha256: String,
    size: u64,
    done: Vec<bool>,
}

/// The `.part` file a fetch of `dst` writes into, beside it.
pub fn part_of(dst: &Path) -> PathBuf {
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dst.with_file_name(format!(".{name}.part"))
}

/// Asks for a URL again, once one is past its time.
pub type Renew<'a> = dyn Fn() -> futures::future::BoxFuture<'a, Result<FileUrl>> + Send + Sync + 'a;

/// Fetches `url`'s file (of `item`) into `part`, checked whole against
/// `want` (and each piece against its hash, where it has them); `progress`
/// is file `i` of a transfer.
#[allow(clippy::too_many_arguments)]
pub async fn fetch(
    http: &Http,
    item: pdm_protocol::ItemId,
    url: FileUrl,
    want: &FileRef,
    part: &Path,
    progress: Option<(Handle, usize)>,
    renew: &Renew<'_>,
) -> Result<()> {
    if let Some(dir) = part.parent() {
        fs::create_dir_all(dir)
            .map_err(io(words::dir_cannot_be_made(&dir.display()).to_string()))?;
    }
    let bad = |version| Error::BadFile {
        item,
        version,
        path: part.to_path_buf(),
    };
    let ranged = url
        .chunks
        .as_ref()
        .filter(|c| want.size > RANGED_FROM && c.size > 0 && !c.sha256.is_empty())
        .cloned();
    let version = url.version;
    let whole = match ranged {
        Some(chunks) => fetch_ranges(http, url, want, &chunks, part, progress, renew).await?,
        None => fetch_whole(http, url, want, part, progress, renew).await?,
    };
    if whole { Ok(()) } else { Err(bad(version)) }
}

/// The whole file in one GET, hashed as it streams: whether it hashed as
/// `want`.
async fn fetch_whole(
    http: &Http,
    mut url: FileUrl,
    want: &FileRef,
    part: &Path,
    progress: Option<(Handle, usize)>,
    renew: &Renew<'_>,
) -> Result<bool> {
    let mut tries = 0;
    loop {
        tries += 1;
        let mut out = File::create(part)
            .map_err(io(
                words::part_cannot_be_written(&part.display()).to_string()
            ))?;
        let told = progress.clone();
        let mut moved = move |n: u64| {
            if let Some((t, i)) = &told {
                t.bytes(*i, n);
            }
        };
        match http.get_into(&url.url, &mut out, &mut moved).await {
            Ok(got) => return Ok(got == *want),
            // a version's own file not in the store: bad, as one unlike it
            Err(Failed::Missing) => return Ok(false),
            Err(Failed::Fatal(e)) => return Err(e),
            Err(_) if tries >= TRIES => {
                return Err(Error::Offline(
                    words::name_could_not_be_fetched_from(&url.name).to_string(),
                ));
            }
            Err(Failed::Expired) => url = renew().await?,
            Err(Failed::Again(why)) => {
                log::info!("fetching {} again: {why}", url.name);
                tokio::time::sleep(backoff(tries)).await;
            }
        }
        // what the stopped try brought is not counted twice
        if let Some((t, i)) = &progress {
            t.restart(*i);
        }
    }
}

/// The file in its pieces' ranges, each checked as it lands, resuming from
/// those a stopped fetch holds: whether it hashed whole as `want`.
#[allow(clippy::too_many_arguments)]
async fn fetch_ranges(
    http: &Http,
    url: FileUrl,
    want: &FileRef,
    chunks: &Chunks,
    part: &Path,
    progress: Option<(Handle, usize)>,
    renew: &Renew<'_>,
) -> Result<bool> {
    let held_at = part_of_json(part);
    let n = chunks.sha256.len();
    // what a stopped fetch of this very file holds
    let done: Vec<bool> = fs::read(&held_at)
        .ok()
        .and_then(|b| serde_json::from_slice::<Held>(&b).ok())
        .filter(|h| h.sha256 == want.sha256 && h.size == want.size && h.done.len() == n)
        .filter(|_| fs::metadata(part).is_ok_and(|m| m.len() == want.size))
        .map(|h| h.done)
        .unwrap_or_else(|| vec![false; n]);
    if done.iter().all(|d| !d) {
        let f = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(part)
            .map_err(io(
                words::part_cannot_be_written(&part.display()).to_string()
            ))?;
        f.set_len(want.size).map_err(io(
            words::part_cannot_be_written(&part.display()).to_string()
        ))?;
    }
    if let Some((t, i)) = &progress {
        for (p, d) in done.iter().enumerate() {
            if *d {
                t.piece(*i, p, Piece::Checked);
                t.piece_bytes(*i, p, piece_len(chunks, want.size, p));
            }
        }
    }
    let url = tokio::sync::Mutex::new(url);
    let file = std::sync::Mutex::new(OpenOptions::new().write(true).open(part).map_err(io(
        words::part_cannot_be_written(&part.display()).to_string(),
    ))?);
    let todo: Vec<usize> = (0..n).filter(|p| !done[*p]).collect();
    // the pieces held, noted as each lands: an app quit mid-fetch drops
    // this future, and the next fetch resumes from the note
    let note = |done: &[bool]| {
        let held = Held {
            sha256: want.sha256.clone(),
            size: want.size,
            done: done.to_vec(),
        };
        let _ = crate::files::write(&held_at, &serde_json::to_vec(&held).expect("a note writes"));
    };
    note(&done);
    let done = std::sync::Mutex::new(done);
    let results: Vec<Result<bool>> = futures::stream::iter(todo)
        .map(|p| {
            let (url, file, progress, done, note) = (&url, &file, progress.as_ref(), &done, &note);
            async move {
                let from = p as u64 * chunks.size;
                let len = piece_len(chunks, want.size, p);
                let came = fetch_piece(
                    http,
                    url,
                    (from, from + len - 1),
                    &chunks.sha256[p],
                    file,
                    progress.map(|(t, i)| (t, *i, p)),
                    renew,
                )
                .await?;
                if came {
                    let mut d = done.lock().expect("the pieces held");
                    d[p] = true;
                    note(&d);
                }
                Ok(came)
            }
        })
        .buffer_unordered(STREAMS)
        .collect()
        .await;
    let mut all_came = true;
    for r in results {
        all_came &= r?;
    }
    // the store's copy is bad: what this fetch holds is let go with it
    if !all_came {
        let _ = fs::remove_file(&held_at);
        let _ = fs::remove_file(part);
        return Ok(false);
    }
    // whole: checked as one, as every file is
    let got = crate::files::hash(part)
        .map_err(io(words::part_cannot_be_read(&part.display()).to_string()))?;
    let _ = fs::remove_file(&held_at);
    if got != *want {
        let _ = fs::remove_file(part);
        return Ok(false);
    }
    Ok(true)
}

/// `url`'s whole file into `part`, hashed as it comes but held to nothing:
/// a file whose hash the caller checks itself, or does not know (an output
/// listed before its file). Answers what it hashed as.
pub async fn fetch_any(http: &Http, url: FileUrl, part: &Path) -> Result<Option<FileRef>> {
    if let Some(dir) = part.parent() {
        fs::create_dir_all(dir)
            .map_err(io(words::dir_cannot_be_made(&dir.display()).to_string()))?;
    }
    let mut tries = 0;
    loop {
        tries += 1;
        let mut out = File::create(part)
            .map_err(io(
                words::part_cannot_be_written(&part.display()).to_string()
            ))?;
        match http.get_into(&url.url, &mut out, &mut |_| {}).await {
            Ok(got) => return Ok(Some(got)),
            Err(Failed::Missing) => {
                let _ = fs::remove_file(part);
                return Ok(None);
            }
            Err(Failed::Fatal(e)) => return Err(e),
            Err(Failed::Expired) => {
                return Err(Error::Offline(
                    words::name_s_url_is_past_its(&url.name).to_string(),
                ));
            }
            Err(_) if tries >= TRIES => {
                return Err(Error::Offline(
                    words::name_could_not_be_fetched_from(&url.name).to_string(),
                ));
            }
            Err(Failed::Again(_)) => tokio::time::sleep(backoff(tries)).await,
        }
    }
}

fn part_of_json(part: &Path) -> PathBuf {
    let name = part
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    part.with_file_name(format!("{name}.json"))
}

fn piece_len(chunks: &Chunks, size: u64, p: usize) -> u64 {
    let from = p as u64 * chunks.size;
    chunks.size.min(size.saturating_sub(from))
}

/// One piece, checked against its hash and written at its place: whether
/// it came so. A piece that comes wrong is fetched again; wrong every try,
/// or not in the store, the store's file is bad, and said so as a bad file
/// is, for a computer that holds it to put it back.
async fn fetch_piece(
    http: &Http,
    url: &tokio::sync::Mutex<FileUrl>,
    range: (u64, u64),
    sha256: &str,
    file: &std::sync::Mutex<File>,
    progress: Option<(&Handle, usize, usize)>,
    renew: &Renew<'_>,
) -> Result<bool> {
    let mut tries = 0;
    loop {
        tries += 1;
        let at = url.lock().await.url.clone();
        // its bytes counted as they come, the piece moving from the first
        // (it waits for one of the streams before that); what a try that
        // stops brought is taken back
        let mut came = 0u64;
        let r = {
            let mut moved = |n: u64| {
                if let Some((t, i, p)) = progress {
                    if came == 0 {
                        t.piece(i, p, Piece::Moving);
                    }
                    t.piece_bytes(i, p, n);
                }
                came += n;
            };
            http.get(&at, Some(range), &mut moved).await
        };
        let right = matches!(&r, Ok(bytes) if hex(&Sha256::digest(bytes)) == sha256);
        if !right && let Some((t, i, p)) = progress {
            t.piece_back(i, p, came);
        }
        match r {
            Ok(bytes) if right => {
                let mut f = file.lock().expect("a part file");
                f.seek(SeekFrom::Start(range.0))
                    .and_then(|_| f.write_all(&bytes))
                    .map_err(io(words::A_FETCHED_PIECE_COULD_NOT_BE.text()))?;
                drop(f);
                if let Some((t, i, p)) = progress {
                    t.piece(i, p, Piece::Checked);
                }
                return Ok(true);
            }
            Ok(_) if tries < TRIES => {
                if let Some((t, i, p)) = progress {
                    t.piece(i, p, Piece::Bad);
                }
            }
            Ok(_) => return Ok(false),
            Err(Failed::Missing) => return Ok(false),
            Err(Failed::Fatal(e)) => return Err(e),
            Err(_) if tries >= TRIES => {
                return Err(Error::Offline(
                    words::A_PIECE_COULD_NOT_BE_FETCHED.text().into(),
                ));
            }
            Err(Failed::Expired) => {
                let fresh = renew().await?;
                url.lock().await.url = fresh.url;
            }
            Err(Failed::Again(why)) => {
                log::info!("fetching a piece again: {why}");
                tokio::time::sleep(backoff(tries)).await;
            }
        }
    }
}

/// Sends `upload`'s files from `paths` (by name), each part tried again
/// where it fails; answers what `store.uploaded` takes. `progress` is the
/// upload's transfer, its files in `upload.files`' order.
pub async fn send(
    http: &Http,
    upload: &Upload,
    paths: &[(String, PathBuf)],
    progress: Option<Handle>,
) -> Result<Vec<UploadedFile>> {
    let mut jobs = Vec::new();
    for (fi, target) in upload.files.iter().enumerate() {
        if target.done {
            if let Some(t) = &progress {
                t.file(fi, crate::transfer::FileState::Done);
            }
            continue;
        }
        let path = paths
            .iter()
            .find(|(n, _)| *n == target.name)
            .map(|(_, p)| p.clone())
            .ok_or_else(|| {
                Error::Protocol(words::name_is_not_this_uploads(&target.name).to_string())
            })?;
        for (pi, part) in target.parts.iter().enumerate() {
            jobs.push((fi, pi, part.clone(), path.clone()));
        }
    }
    // each file's parts not yet sent: a file is done with its last, its row
    // gone, not once every file is (a file started before its turn read as
    // moving the whole time)
    let left: Arc<Vec<AtomicUsize>> = Arc::new(
        upload
            .files
            .iter()
            .map(|t| AtomicUsize::new(t.parts.len()))
            .collect(),
    );
    let begun: Arc<Vec<AtomicBool>> = Arc::new(
        upload
            .files
            .iter()
            .map(|_| AtomicBool::new(false))
            .collect(),
    );
    let results: Vec<(usize, usize, Result<String>)> = futures::stream::iter(jobs)
        .map(|(fi, pi, part, path)| {
            let (progress, left) = (progress.clone(), left.clone());
            let told = progress.clone().map(|t| Told {
                t,
                file: fi,
                piece: pi,
                begun: begun.clone(),
            });
            async move {
                let r = send_part(http, &part, &path, told).await;
                if let (Ok(_), Some(t)) = (&r, &progress) {
                    t.piece(fi, pi, Piece::Checked);
                    if left[fi].fetch_sub(1, Ordering::SeqCst) == 1 {
                        t.file(fi, crate::transfer::FileState::Done);
                    }
                }
                (fi, pi, r)
            }
        })
        .buffer_unordered(STREAMS)
        .collect()
        .await;
    let mut out: Vec<UploadedFile> = upload
        .files
        .iter()
        .map(|t| UploadedFile {
            name: t.name.clone(),
            etags: vec![String::new(); t.parts.iter().filter(|p| p.number > 0).count()],
        })
        .collect();
    for (fi, pi, r) in results {
        let etag = r?;
        if upload.files[fi].parts[pi].number > 0 {
            out[fi].etags[pi] = etag;
        }
    }
    if let Some(t) = &progress {
        for (fi, target) in upload.files.iter().enumerate() {
            if !target.done {
                t.file(fi, crate::transfer::FileState::Done);
            }
        }
    }
    Ok(out)
}

/// Where a part being sent tells how it goes.
#[derive(Clone)]
struct Told {
    t: Handle,
    file: usize,
    piece: usize,
    /// Each file of the upload: whether it has started.
    begun: Arc<Vec<AtomicBool>>,
}

impl Told {
    /// `n` bytes the socket took. The first of a try marks its piece
    /// moving, and the first of its file starts it: a part waits for one of
    /// the streams every upload shares (`Http::streams`), and until it has
    /// one it is not moving (four items of an Add at once listed every
    /// piece of each as moving).
    fn moved(&self, first: bool, n: u64) {
        if first {
            if !self.begun[self.file].swap(true, Ordering::SeqCst) {
                self.t.start(self.file);
            }
            self.t.piece(self.file, self.piece, Piece::Moving);
        }
        self.t.piece_bytes(self.file, self.piece, n);
    }
}

/// Sends one part, its bytes told to `told`'s file as they go and taken
/// back where a try stops part way.
async fn send_part(
    http: &Http,
    part: &pdm_protocol::methods::PartUrl,
    path: &Path,
    told: Option<Told>,
) -> Result<String> {
    let (from, len, p) = (part.from, part.len, path.to_path_buf());
    let bytes = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
        let mut f = File::open(&p)?;
        f.seek(SeekFrom::Start(from))?;
        let mut buf = vec![0u8; len as usize];
        f.read_exact(&mut buf)?;
        Ok(buf)
    })
    .await
    .map_err(|e| Error::io(words::A_FILE_TO_SEND.text())(std::io::Error::other(e)))?
    .map_err(io(words::path_cannot_be_read(&path.display()).to_string()))?;
    let bytes = Bytes::from(bytes);
    // what this try has counted so far
    let sent = Arc::new(AtomicU64::new(0));
    let moved: Arc<dyn Fn(u64) + Send + Sync> = {
        let (sent, told) = (sent.clone(), told.clone());
        Arc::new(move |n| {
            let was = sent.fetch_add(n, Ordering::Relaxed);
            if let Some(t) = &told {
                t.moved(was == 0, n);
            }
        })
    };
    let mut tries = 0;
    loop {
        tries += 1;
        let r = http.put(&part.url, bytes.clone(), moved.clone()).await;
        if r.is_err() {
            let counted = sent.swap(0, Ordering::Relaxed);
            if let Some(t) = &told {
                t.t.piece_back(t.file, t.piece, counted);
            }
        }
        match r {
            Ok(etag) => return Ok(etag),
            Err(Failed::Missing) => return Err(missing(words::AN_UPLOADS_PART.text())),
            Err(Failed::Fatal(e)) => return Err(e),
            Err(Failed::Expired) => {
                return Err(Error::Offline(
                    words::THE_STORES_URL_TO_SEND_TO.text().into(),
                ));
            }
            Err(_) if tries >= TRIES => {
                return Err(Error::Offline(
                    words::A_PART_COULD_NOT_BE_SENT.text().into(),
                ));
            }
            Err(Failed::Again(why)) => {
                log::info!("sending a part again: {why}");
                tokio::time::sleep(backoff(tries)).await;
            }
        }
    }
}
