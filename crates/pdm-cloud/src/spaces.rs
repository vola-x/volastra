//! A Spaces bucket made over S3: the one call DigitalOcean's own API has
//! no endpoint for. `PUT /<bucket>` at the region's endpoint, path style,
//! signed with AWS's Signature Version 4 in its headers, as the server's
//! store signs (`pdm-server`'s `s3.rs`, whose signing this repeats for
//! this one call rather than pulling the server into the app).
//!
//! Tried against a local S3 server (MinIO) only, never against Spaces.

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
    Taken(String),
    /// Spaces refused it (its status and words): the bucket was not made.
    Refused(u16, String),
    /// No answer came: the bucket may have been made.
    Unanswered(String),
}

/// Makes `bucket`. A bucket already this key's is made already; a key
/// just made can take a few seconds to be known, so a refusal is asked
/// again for half a minute before it is the answer.
pub async fn create_bucket(s3: &S3<'_>, bucket: &str) -> Result<(), BucketError> {
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<Https, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let mut tries = 0;
    loop {
        let (status, body) = put_bucket(&client, s3, bucket)
            .await
            .map_err(BucketError::Unanswered)?;
        match status {
            200..=299 => return Ok(()),
            409 if body.contains("BucketAlreadyOwnedByYou") => return Ok(()),
            409 => {
                return Err(BucketError::Taken(format!(
                    "Another account already uses the bucket name {bucket}. Choose Retry to try another name."
                )));
            }
            403 if tries < 6 => {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            s => {
                let said: String = body.chars().take(300).collect();
                return Err(BucketError::Refused(s, said));
            }
        }
    }
}

async fn put_bucket(
    client: &Client<Https, Full<Bytes>>,
    s3: &S3<'_>,
    bucket: &str,
) -> Result<(u16, String), String> {
    let base = s3.endpoint.trim_end_matches('/');
    let host = base.split("://").nth(1).unwrap_or(base).to_owned();
    let path = format!("/{bucket}");
    let (date, stamp) = amz_dates(SystemTime::now());
    let scope = format!("{date}/{}/s3/aws4_request", s3.region);
    let payload = hex(&Sha256::digest(b""));
    let names = "host;x-amz-content-sha256;x-amz-date";
    let canonical = format!(
        "PUT\n{path}\n\nhost:{host}\nx-amz-content-sha256:{payload}\nx-amz-date:{stamp}\n\n{names}\n{payload}"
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
        .method("PUT")
        .uri(format!("{base}{path}"))
        .header("x-amz-content-sha256", payload)
        .header("x-amz-date", stamp)
        .header("authorization", auth)
        .body(Full::new(Bytes::new()))
        .map_err(|e| e.to_string())?;
    let resp = tokio::time::timeout(Duration::from_secs(30), client.request(req))
        .await
        .map_err(|_| "Spaces took too long to respond".to_owned())?
        .map_err(|e| format!("Spaces could not be reached: {e}"))?;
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
