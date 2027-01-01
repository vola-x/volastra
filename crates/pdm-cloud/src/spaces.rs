//! A Spaces bucket made, emptied and deleted over S3, which DigitalOcean's
//! own API has no endpoint for. Each call is at the region's endpoint, path
//! style, signed with AWS's Signature Version 4 in its headers, as the server's
//! store signs (`pdm-server`'s `s3.rs`, whose signing this repeats for
//! these few calls rather than pulling the server into the app).
//!
//! Tried against a local S3 server (MinIO) only, never against Spaces.

use cad_words::Text;
use cad_words::pdm_cloud::spaces as words;
use futures::StreamExt as _;
use http_body_util::{BodyExt, Full};
use hyper::Request;
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type Https = hyper_rustls::HttpsConnector<HttpConnector>;

/// An S3 endpoint and a key that may make buckets there.
pub struct S3<'a> {
    /// `https://fra1.digitaloceanspaces.com`, or a local server's.
    pub endpoint: &'a str,
    /// What the signature names: the region's slug on Spaces.
    pub region: &'a str,
    pub key_id: &'a str,
    pub secret: &'a str,
}

/// The region's endpoint on Spaces.
pub fn endpoint(region: &str) -> String {
    format!("https://{region}.digitaloceanspaces.com")
}

/// A bucket name of its own: Spaces' names are shared by every account in
/// a region, so `imbrex` alone is someone else's.
pub fn bucket_name() -> String {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    let tail: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{tail}", cad_brand::PDM_ID)
}

/// Why a bucket was not made.
#[derive(Debug)]
pub enum BucketError {
    /// The name is another account's: the bucket was not made.
    Taken(Text),
    /// Spaces refused it (its status and words): the bucket was not made.
    Refused(u16, String),
    /// No answer came: the bucket may have been made.
    Unanswered(Text),
}

/// Makes `bucket`. A bucket already this key's is made already.
pub async fn create_bucket(s3: &S3<'_>, bucket: &str) -> Result<(), BucketError> {
    let (status, body) = known(&client(), s3, "PUT", &format!("/{bucket}"), &[]).await?;
    match status {
        200..=299 => Ok(()),
        409 if body.contains("BucketAlreadyOwnedByYou") => Ok(()),
        409 => Err(BucketError::Taken(words::the_bucket_name_is_taken(&bucket))),
        s => Err(refused(s, &body)),
    }
}

/// Deletes up to a thousand of `bucket`'s files, and the uploads to it that
/// were begun and never finished, which keep it from being deleted too: how
/// many. None where the bucket is not there.
pub async fn empty_bucket(s3: &S3<'_>, bucket: &str) -> Result<usize, BucketError> {
    let client = client();
    let base = format!("/{bucket}");
    let (status, files) = known(
        &client,
        s3,
        "GET",
        &base,
        &[
            ("encoding-type", "url"),
            ("list-type", "2"),
            ("max-keys", "1000"),
        ],
    )
    .await?;
    match status {
        200..=299 => {}
        404 => return Ok(0),
        s => return Err(refused(s, &files)),
    }
    let mut gone: Vec<(String, Option<String>)> = inside(&files, "Contents")
        .filter_map(|f| Some((unescaped(inside(f, "Key").next()?, true), None)))
        .collect();
    if gone.is_empty() {
        let (status, parts) = known(&client, s3, "GET", &base, &[("uploads", "")]).await?;
        // a store without them answers that it has no such call
        if (200..=299).contains(&status) {
            gone = inside(&parts, "Upload")
                .filter_map(|u| {
                    Some((
                        unescaped(inside(u, "Key").next()?, false),
                        Some(unescaped(inside(u, "UploadId").next()?, false)),
                    ))
                })
                .collect();
        }
    }
    let n = gone.len();
    let mut calls = futures::stream::iter(gone.into_iter().map(|(key, upload)| {
        let (client, base) = (&client, &base);
        async move {
            let path = format!("{base}/{key}");
            let query: Vec<(&str, &str)> =
                upload.iter().map(|u| ("uploadId", u.as_str())).collect();
            known(client, s3, "DELETE", &path, &query).await
        }
    }))
    .buffer_unordered(AT_ONCE);
    while let Some(r) = calls.next().await {
        let (status, body) = r?;
        if !(200..=299).contains(&status) && status != 404 {
            return Err(refused(status, &body));
        }
    }
    Ok(n)
}

/// Deletes `bucket`: false while it has files in it.
pub async fn delete_bucket(s3: &S3<'_>, bucket: &str) -> Result<bool, BucketError> {
    let (status, body) = known(&client(), s3, "DELETE", &format!("/{bucket}"), &[]).await?;
    match status {
        200..=299 | 404 => Ok(true),
        409 => Ok(false),
        s => Err(refused(s, &body)),
    }
}

/// How many files are deleted at once.
const AT_ONCE: usize = 16;

fn client() -> Client<Https, Full<Bytes>> {
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    Client::builder(TokioExecutor::new()).build(https)
}

fn refused(status: u16, body: &str) -> BucketError {
    BucketError::Refused(status, body.chars().take(300).collect())
}

/// A call's answer. A key just made can take a few seconds to be known, so a
/// refusal is asked again for half a minute before it is the answer.
async fn known(
    client: &Client<Https, Full<Bytes>>,
    s3: &S3<'_>,
    method: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<(u16, String), BucketError> {
    let mut tries = 0;
    loop {
        let r = call(client, s3, method, path, query)
            .await
            .map_err(BucketError::Unanswered)?;
        if r.0 != 403 || tries == 6 {
            return Ok(r);
        }
        tries += 1;
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// What is inside each `<tag>` of `xml`, a list as S3 answers it: flat, and
/// never one of a name inside another of the same.
fn inside<'a>(xml: &'a str, tag: &str) -> impl Iterator<Item = &'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut rest = xml;
    std::iter::from_fn(move || {
        let from = rest.find(&open)? + open.len();
        let to = from + rest[from..].find(&close)?;
        let found = &rest[from..to];
        rest = &rest[to + close.len()..];
        Some(found)
    })
}

/// A name as it is, from a list: its XML undone, and the address's encoding it
/// was asked for in (`url`).
fn unescaped(name: &str, url: bool) -> String {
    let s = name
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    if !url {
        return s;
    }
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(if b[i] == b'+' { b' ' } else { b[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `s` as an address and its signature have it: all but letters, digits and
/// `-_.~` encoded, and a path's `/` too unless `path`.
fn encoded(s: &str, path: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || (path && b == b'/') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One signed call with nothing in it: its status and answer. `query` is in
/// the order of its names, as the signature has it.
async fn call(
    client: &Client<Https, Full<Bytes>>,
    s3: &S3<'_>,
    method: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<(u16, String), Text> {
    let base = s3.endpoint.trim_end_matches('/');
    let host = base.split("://").nth(1).unwrap_or(base).to_owned();
    let path = encoded(path, true);
    let query = query
        .iter()
        .map(|(k, v)| format!("{}={}", encoded(k, false), encoded(v, false)))
        .collect::<Vec<_>>()
        .join("&");
    let (date, stamp) = amz_dates(SystemTime::now());
    let scope = format!("{date}/{}/s3/aws4_request", s3.region);
    let payload = hex(&Sha256::digest(b""));
    let names = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!(
        "{method}\n{path}\n{query}\nhost:{host}\nx-amz-content-sha256:{payload}\nx-amz-date:{stamp}\n\n{names}\n{payload}"
    );
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
        hex(&Sha256::digest(canonical.as_bytes()))
    );
    let k = hmac(format!("AWS4{}", s3.secret).as_bytes(), date.as_bytes());
    let k = hmac(&k, s3.region.as_bytes());
    let k = hmac(&k, b"s3");
    let k = hmac(&k, b"aws4_request");
    let signature = hex(&hmac(&k, to_sign.as_bytes()));
    let auth = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={signature}",
        s3.key_id
    );
    let req = Request::builder()
        .method(method)
        .uri(if query.is_empty() {
            format!("{base}{path}")
        } else {
            format!("{base}{path}?{query}")
        })
        .header("x-amz-content-sha256", payload)
        .header("x-amz-date", stamp)
        .header("authorization", auth)
        .body(Full::new(Bytes::new()))
        .map_err(|e| Text::verbatim(e.to_string()))?;
    let resp = tokio::time::timeout(Duration::from_secs(30), client.request(req))
        .await
        .map_err(|_| Text::from(words::SPACES_TOOK_TOO_LONG))?
        .map_err(|e| words::spaces_could_not_be_reached(&e))?;
    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .collect()
        .await
        .map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned())
        .unwrap_or_default();
    Ok((status, body))
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::Mac;
    // HMAC takes a key of any length: an invariant of the construction
    let mut m = hmac::Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `20261119` and `20261119T102030Z`, in UTC.
fn amz_dates(t: SystemTime) -> (String, String) {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days as i64);
    let date = format!("{y:04}{m:02}{d:02}");
    let stamp = format!(
        "{date}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    );
    (date, stamp)
}

/// The year, month and day `days` after 1970-01-01 (Howard Hinnant's
/// days-to-civil).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
