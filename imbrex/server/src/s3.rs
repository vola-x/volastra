//! The store as an S3 bucket: DigitalOcean
//! Spaces in the cloud, a local S3 server (Garage) on a NAS. The server
//! holds the bucket's key and no computer does: it answers the app with
//! URLs signed for a few minutes (SigV4, query-signed), and the bytes go
//! between the computer and the bucket, never through the server. Its own
//! calls (a multipart upload begun and completed, a copy at commit, a
//! version's record, sweeping) are signed the same way in headers.
//!
//! Written once: a computer's URLs write only `staging/<upload>/...`; the
//! server copies into `<item>/<version>/<name>` at commit, and never signs a
//! URL that writes there.

use axum::body::Bytes;
use hmac::{Hmac, Mac};
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where the staging copies of uploads go, under the bucket.
pub const STAGING: &str = "staging";

/// How a bucket is reached, from the server's settings
/// (`IMBREX_S3_*`).
#[derive(Clone, Debug)]
pub struct S3Config {
    /// What the server calls: `https://fra1.digitaloceanspaces.com`, or
    /// `http://garage:3900` inside a compose.
    pub endpoint: Endpoint,
    /// What computers are sent to, when it differs (a local S3 server
    /// behind Caddy): the URLs are signed for it.
    pub public: Option<Endpoint>,
    pub bucket: String,
    /// `fra1`, `us-east-1`, `garage`: what the signature names.
    pub region: String,
    pub key_id: String,
    pub secret: String,
    /// `https://host/bucket/key` rather than `https://bucket.host/key`:
    /// every S3 server takes it, a local one often only it.
    pub path_style: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub https: bool,
    pub host: String,
    pub port: Option<u16>,
    /// A path the proxy in front strips before the S3 server sees the
    /// request (`/s3`, Caddy's `handle_path` on one machine): in the URL,
    /// never in the signature, which is over the path the S3 server gets.
    /// Empty for an S3 server reached as it is.
    pub prefix: String,
}

impl Endpoint {
    /// `https://fra1.digitaloceanspaces.com`, `http://garage:3900`,
    /// `https://imbrex.example.com/s3` (a prefix the proxy strips).
    pub fn parse(url: &str) -> Option<Endpoint> {
        let url = url.trim().trim_end_matches('/');
        // no scheme is https, as Caddy takes an address without one
        let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else if url.contains("://") {
            return None;
        } else {
            (true, url)
        };
        let (rest, prefix) = match rest.split_once('/') {
            Some((r, p)) => {
                let ok = p
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
                if !ok || p.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
                    return None;
                }
                (r, format!("/{p}"))
            }
            None => (rest, String::new()),
        };
        if rest.is_empty() {
            return None;
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(']') || rest.starts_with('[') => match p.parse() {
                Ok(p) => (h.to_owned(), Some(p)),
                Err(_) => (rest.to_owned(), None),
            },
            _ => (rest.to_owned(), None),
        };
        Some(Endpoint {
            https,
            host,
            port,
            prefix,
        })
    }

    /// `host` or `host:port`, as the `Host` header and the signature say.
    fn authority(&self) -> String {
        match self.port {
            Some(p) if !(self.https && p == 443 || !self.https && p == 80) => {
                format!("{}:{p}", self.host)
            }
            _ => self.host.clone(),
        }
    }

    fn scheme(&self) -> &'static str {
        if self.https { "https" } else { "http" }
    }
}

/// A call to the bucket that failed.
#[derive(Debug, thiserror::Error)]
pub enum S3Error {
    #[error("the store could not be reached: {0}")]
    Unreachable(String),
    #[error("the store responded with {status} to {what}: {body}")]
    Answered {
        what: String,
        status: u16,
        body: String,
    },
    #[error("the store's response to {0} could not be read")]
    Unread(String),
}

type Https = hyper_rustls::HttpsConnector<HttpConnector>;

/// The bucket, and a client to it kept alive.
#[derive(Clone)]
pub struct S3 {
    cfg: S3Config,
    client: Client<Https, Full<Bytes>>,
}

/// An object as a listing names it.
#[derive(Clone, Debug)]
pub struct Listed {
    pub key: String,
    pub size: u64,
}

impl S3 {
    pub fn new(cfg: S3Config) -> S3 {
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();
        let client = Client::builder(TokioExecutor::new()).build(https);
        S3 { cfg, client }
    }

    pub fn config(&self) -> &S3Config {
        &self.cfg
    }

    /// A URL computers use to `method` the object at `key` for `expires`
    /// (and the `query` an operation takes: a part's number and upload).
    pub fn presign(
        &self,
        method: &str,
        key: &str,
        query: &[(&str, String)],
        expires: Duration,
    ) -> String {
        let at = self.cfg.public.as_ref().unwrap_or(&self.cfg.endpoint);
        let (host, path) = self.host_and_path(at, key);
        let now = SystemTime::now();
        let (date, stamp) = amz_dates(now);
        let scope = format!("{date}/{}/s3/aws4_request", self.cfg.region);
        let mut q: Vec<(String, String)> = query
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        q.push(("X-Amz-Algorithm".into(), "AWS4-HMAC-SHA256".into()));
        q.push((
            "X-Amz-Credential".into(),
            format!("{}/{scope}", self.cfg.key_id),
        ));
        q.push(("X-Amz-Date".into(), stamp.clone()));
        q.push((
            "X-Amz-Expires".into(),
            expires.as_secs().clamp(1, 604_800).to_string(),
        ));
        q.push(("X-Amz-SignedHeaders".into(), "host".into()));
        let query = canonical_query(&q);
        let canonical = format!("{method}\n{path}\n{query}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD");
        let signature = self.signature(&date, &stamp, &scope, &canonical);
        format!(
            "{}://{host}{}{path}?{query}&X-Amz-Signature={signature}",
            at.scheme(),
            at.prefix
        )
    }

    /// The object's size, or none when it is not there.
    pub async fn head(&self, key: &str) -> Result<Option<u64>, S3Error> {
        let (status, headers, _) = self.send(Method::HEAD, key, &[], &[], Bytes::new()).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(answered(format!("HEAD {key}"), status, Bytes::new()));
        }
        Ok(headers
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok()))
    }

    /// Writes `body` as the object at `key`.
    pub async fn put(&self, key: &str, body: Bytes, content_type: &str) -> Result<(), S3Error> {
        let (status, _, answer) = self
            .send(
                Method::PUT,
                key,
                &[],
                &[("content-type", content_type.to_owned())],
                body,
            )
            .await?;
        if !status.is_success() {
            return Err(answered(format!("PUT {key}"), status, answer));
        }
        Ok(())
    }

    /// The object at `key`, whole.
    pub async fn get(&self, key: &str) -> Result<Option<Bytes>, S3Error> {
        let (status, _, body) = self.send(Method::GET, key, &[], &[], Bytes::new()).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(answered(format!("GET {key}"), status, body));
        }
        Ok(Some(body))
    }

    /// Begins a multipart upload of `key`: its upload id.
    pub async fn begin_parts(&self, key: &str) -> Result<String, S3Error> {
        let (status, _, body) = self
            .send(
                Method::POST,
                key,
                &[("uploads", String::new())],
                &[],
                Bytes::new(),
            )
            .await?;
        if !status.is_success() {
            return Err(answered(format!("begin parts of {key}"), status, body));
        }
        tag(&body, "UploadId").ok_or_else(|| S3Error::Unread(format!("begin parts of {key}")))
    }

    /// Completes a multipart upload from its parts' ETags, in order.
    pub async fn complete_parts(
        &self,
        key: &str,
        upload: &str,
        etags: &[String],
    ) -> Result<(), S3Error> {
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (i, e) in etags.iter().enumerate() {
            let _ = write!(
                xml,
                "<Part><PartNumber>{}</PartNumber><ETag>{}</ETag></Part>",
                i + 1,
                escape(e)
            );
        }
        xml.push_str("</CompleteMultipartUpload>");
        let (status, _, body) = self
            .send(
                Method::POST,
                key,
                &[("uploadId", upload.to_owned())],
                &[("content-type", "application/xml".into())],
                Bytes::from(xml),
            )
            .await?;
        // S3 may answer 200 with an error inside
        if !status.is_success() || tag(&body, "Code").is_some() {
            return Err(answered(format!("complete parts of {key}"), status, body));
        }
        Ok(())
    }

    /// Abandons a multipart upload, its parts freed.
    pub async fn abort_parts(&self, key: &str, upload: &str) -> Result<(), S3Error> {
        let (status, _, body) = self
            .send(
                Method::DELETE,
                key,
                &[("uploadId", upload.to_owned())],
                &[],
                Bytes::new(),
            )
            .await?;
        if !status.is_success() && status != StatusCode::NOT_FOUND {
            return Err(answered(format!("abort parts of {key}"), status, body));
        }
        Ok(())
    }

    /// Copies the object at `from` to `to`, inside the bucket.
    pub async fn copy(&self, from: &str, to: &str) -> Result<(), S3Error> {
        let source = format!("/{}/{}", self.cfg.bucket, uri_encode(from, false));
        let (status, _, body) = self
            .send(
                Method::PUT,
                to,
                &[],
                &[("x-amz-copy-source", source)],
                Bytes::new(),
            )
            .await?;
        if !status.is_success() || tag(&body, "Code").is_some() {
            return Err(answered(format!("copy {from} to {to}"), status, body));
        }
        Ok(())
    }

    pub async fn delete(&self, key: &str) -> Result<(), S3Error> {
        let (status, _, body) = self
            .send(Method::DELETE, key, &[], &[], Bytes::new())
            .await?;
        if !status.is_success() && status != StatusCode::NOT_FOUND {
            return Err(answered(format!("DELETE {key}"), status, body));
        }
        Ok(())
    }

    /// Every object under `prefix`.
    pub async fn list(&self, prefix: &str) -> Result<Vec<Listed>, S3Error> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut q = vec![("list-type", "2".to_owned()), ("prefix", prefix.to_owned())];
            if let Some(t) = &token {
                q.push(("continuation-token", t.clone()));
            }
            let (status, _, body) = self.send(Method::GET, "", &q, &[], Bytes::new()).await?;
            if !status.is_success() {
                return Err(answered(format!("list {prefix}"), status, body));
            }
            let text = String::from_utf8_lossy(&body);
            for item in text.split("<Contents>").skip(1) {
                let key = tag(item.as_bytes(), "Key");
                let size = tag(item.as_bytes(), "Size").and_then(|s| s.parse().ok());
                if let (Some(key), Some(size)) = (key, size) {
                    out.push(Listed { key, size });
                }
            }
            token = (tag(&body, "IsTruncated").as_deref() == Some("true"))
                .then(|| tag(&body, "NextContinuationToken"))
                .flatten();
            if token.is_none() {
                return Ok(out);
            }
        }
    }

    /// One request to the bucket, signed in its headers.
    async fn send(
        &self,
        method: Method,
        key: &str,
        query: &[(&str, String)],
        headers: &[(&str, String)],
        body: Bytes,
    ) -> Result<(StatusCode, hyper::HeaderMap, Bytes), S3Error> {
        let at = &self.cfg.endpoint;
        let (host, path) = self.host_and_path(at, key);
        let (date, stamp) = amz_dates(SystemTime::now());
        let scope = format!("{date}/{}/s3/aws4_request", self.cfg.region);
        let payload = hex(&Sha256::digest(&body));
        let mut signed: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_owned()))
            .collect();
        signed.push(("host".into(), host.clone()));
        signed.push(("x-amz-content-sha256".into(), payload.clone()));
        signed.push(("x-amz-date".into(), stamp.clone()));
        signed.sort();
        let names: Vec<&str> = signed.iter().map(|(k, _)| k.as_str()).collect();
        let names = names.join(";");
        let mut canon_headers = String::new();
        for (k, v) in &signed {
            let _ = writeln!(canon_headers, "{k}:{v}");
        }
        let q: Vec<(String, String)> = query
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let query = canonical_query(&q);
        let canonical = format!(
            "{}\n{path}\n{query}\n{canon_headers}\n{names}\n{payload}",
            method.as_str()
        );
        let signature = self.signature(&date, &stamp, &scope, &canonical);
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={signature}",
            self.cfg.key_id
        );
        let uri = if query.is_empty() {
            format!("{}://{host}{}{path}", at.scheme(), at.prefix)
        } else {
            format!("{}://{host}{}{path}?{query}", at.scheme(), at.prefix)
        };
        let mut req = Request::builder().method(method).uri(&uri);
        for (k, v) in &signed {
            if k != "host" {
                req = req.header(k.as_str(), v.as_str());
            }
        }
        let req = req
            .header("authorization", auth)
            .body(Full::new(body))
            .map_err(|e| S3Error::Unreachable(e.to_string()))?;
        let resp = tokio::time::timeout(Duration::from_secs(120), self.client.request(req))
            .await
            .map_err(|_| S3Error::Unreachable(format!("{uri} took too long to respond")))?
            .map_err(|e| S3Error::Unreachable(format!("{uri}: {e}")))?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| S3Error::Unreachable(format!("{uri}: {e}")))?
            .to_bytes();
        Ok((status, headers, body))
    }

    fn host_and_path(&self, at: &Endpoint, key: &str) -> (String, String) {
        let key = uri_encode(key, false);
        if self.cfg.path_style {
            let path = if key.is_empty() {
                format!("/{}", self.cfg.bucket)
            } else {
                format!("/{}/{key}", self.cfg.bucket)
            };
            (at.authority(), path)
        } else {
            (
                format!("{}.{}", self.cfg.bucket, at.authority()),
                format!("/{key}"),
            )
        }
    }

    fn signature(&self, date: &str, stamp: &str, scope: &str, canonical: &str) -> String {
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
            hex(&Sha256::digest(canonical.as_bytes()))
        );
        let k = hmac(
            format!("AWS4{}", self.cfg.secret).as_bytes(),
            date.as_bytes(),
        );
        let k = hmac(&k, self.cfg.region.as_bytes());
        let k = hmac(&k, b"s3");
        let k = hmac(&k, b"aws4_request");
        hex(&hmac(&k, to_sign.as_bytes()))
    }
}

fn answered(what: String, status: StatusCode, body: Bytes) -> S3Error {
    S3Error::Answered {
        what,
        status: status.as_u16(),
        body: String::from_utf8_lossy(&body).chars().take(400).collect(),
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    // HMAC takes a key of any length: an invariant of the construction
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SigV4's encoding: every byte but the unreserved ones as `%XX`, `/` kept
/// in a path.
pub fn uri_encode(s: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b'/' if !encode_slash => out.push('/'),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn canonical_query(q: &[(String, String)]) -> String {
    let mut q: Vec<(String, String)> = q
        .iter()
        .map(|(k, v)| (uri_encode(k, true), uri_encode(v, true)))
        .collect();
    q.sort();
    q.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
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

/// The text of the first `<name>` in an XML answer, its entities read.
fn tag(xml: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(xml).ok()?;
    let open = format!("<{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{name}>"))? + start;
    Some(unescape(&text[start..end]))
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
