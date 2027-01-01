//! DigitalOcean's API (`https://api.digitalocean.com/v2`), written from its
//! reference and its OpenAPI specification (github.com/digitalocean/openapi).
//!
//! What each call is, from the reference:
//! - `POST /v2/databases` {name, engine "pg", version, region, size,
//!   num_nodes} → `database.id`; `GET /v2/databases/{id}` → `database.status`
//!   ("creating", then "online") and `database.connection.uri`.
//! - `POST /v2/reserved_ips` {region} → `reserved_ip.ip`, reserved to the
//!   region (billed while unassigned); `POST /v2/reserved_ips/{ip}/actions`
//!   {type "assign", droplet_id}.
//! - `POST /v2/droplets` {name, region, size, image, user_data (at most 64
//!   KiB)} → `droplet.id`, 202 queued; `GET /v2/droplets/{id}` →
//!   `droplet.status` ("new", "active", "off", "archive").
//! - `POST /v2/firewalls` {name, inbound_rules [{protocol, ports, sources
//!   {addresses}}], outbound_rules, droplet_ids}.
//! - Spaces: `POST /v2/spaces/keys` {name, grants [{bucket, permission}]}
//!   → `key.access_key`, `key.secret_key`; permission `read`, `readwrite`
//!   or `fullaccess` (bucket `""`: every bucket); `DELETE
//!   /v2/spaces/keys/{access_key}`. The API has no call that makes a
//!   bucket: it is made over S3 ([`crate::spaces`]) with a full-access key
//!   made for that alone and deleted after, then the server gets a key for
//!   its bucket alone. DigitalOcean's API reference has these; its "How to
//!   Manage Access" guide still says keys cannot be made by the API.
//! - `GET https://cloud.digitalocean.com/v1/oauth/token/info` → `scopes`
//!   (`droplet:create`, …), what the token may do. It is not in the reference;
//!   DigitalOcean's own `doctl` uses it. Where it does not answer so,
//!   [`DigitalOcean::scopes`] tries the calls: a token without a call's scope
//!   is answered 403 before the call is read, and one with it 422 for a call
//!   that says too little.

use crate::cloud::{Cloud, CloudError, Fut, Heard, Made, Pointed, Record};
use cad_words::Text;
use cad_words::pdm_cloud::digitalocean as words;
use futures::FutureExt as _;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use std::time::Duration;

const API: &str = "https://api.digitalocean.com/v2";
const TOKEN_INFO: &str = "https://cloud.digitalocean.com/v1/oauth/token/info";

type Https = hyper_rustls::HttpsConnector<HttpConnector>;

pub struct DigitalOcean {
    token: String,
    client: Client<Https, Full<Bytes>>,
}

impl DigitalOcean {
    pub fn new(token: String) -> DigitalOcean {
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();
        DigitalOcean {
            token,
            client: Client::builder(TokioExecutor::new()).build(https),
        }
    }

    async fn api(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, CloudError> {
        self.ask(method, &format!("{API}{path}"), path, body).await
    }

    /// [`Self::api`], for a call at `url`; `path` is what an error calls it.
    async fn ask(
        &self,
        method: Method,
        url: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, CloudError> {
        let what = format!("{method} {path}");
        let req = Request::builder()
            .method(method)
            .uri(url)
            .header("authorization", format!("Bearer {}", self.token))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                body.map(|b| b.to_string()).unwrap_or_default(),
            )))
            .map_err(|e| CloudError::Other(system(e)))?;
        let resp = tokio::time::timeout(Duration::from_secs(30), self.client.request(req))
            .await
            .map_err(|_| CloudError::Unreachable(words::what_took_too_long(&what)))?
            .map_err(|e| CloudError::Unreachable(system(e)))?;
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| CloudError::Unreachable(system(e)))?
            .to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let message = || {
            v.get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match status.as_u16() {
            200..=299 => Ok(v),
            401 => Err(CloudError::Refused(message())),
            403 => Err(CloudError::Forbidden(message())),
            s => Err(CloudError::Answered {
                // the call, as DigitalOcean's reference names it
                what: Text::verbatim(what),
                status: s,
                message: message(),
            }),
        }
    }

    /// What the token may do, as DigitalOcean lists it (`droplet:create`).
    /// Nothing is made, and nothing in the account is read.
    pub async fn scopes(&self) -> Result<Vec<String>, CloudError> {
        match self
            .ask(Method::GET, TOKEN_INFO, "/oauth/token/info", None)
            .await
        {
            Ok(v) => {
                let listed: Vec<String> = v["scopes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect();
                if !listed.is_empty() {
                    return Ok(listed);
                }
            }
            Err(e @ (CloudError::Refused(_) | CloudError::Unreachable(_))) => return Err(e),
            Err(_) => {}
        }
        self.try_scopes().await
    }

    /// The scopes found by trying the calls that need them. Each that makes
    /// something is sent with nothing in it, which DigitalOcean refuses as
    /// incomplete where the token may make it. The account's domains and its
    /// Spaces keys are only ever read here: a token that may read them counts
    /// as one that may do the rest, and one that may not is told so by the
    /// build, which shows the DNS record to add instead. Whether it may delete is
    /// never tried, and so never counted.
    async fn try_scopes(&self) -> Result<Vec<String>, CloudError> {
        let post = || (Method::POST, Some(json!({})));
        let get = || (Method::GET, None);
        let calls = [
            (&["droplet:read"][..], "/droplets?per_page=1", get()),
            (&["droplet:create"], "/droplets", post()),
            (&["reserved_ip:create"], "/reserved_ips", post()),
            (
                &["reserved_ip:update"],
                "/reserved_ips/192.0.2.1/actions",
                post(),
            ),
            (&["firewall:create"], "/firewalls", post()),
            (&["database:read"], "/databases?per_page=1", get()),
            (&["database:create"], "/databases", post()),
            (
                &[
                    "spaces_key:read",
                    "spaces_key:create_credentials",
                    "spaces_key:delete",
                ],
                "/spaces/keys?per_page=1",
                get(),
            ),
            (
                &["domain:read", "domain:create", "domain:update"],
                "/domains?per_page=1",
                get(),
            ),
        ];
        let mut has = Vec::new();
        for (scopes, path, (method, body)) in calls {
            match self.api(method, path, body).await {
                Err(CloudError::Forbidden(_)) => {}
                // asked for with nothing in it: refused as incomplete
                Ok(_) | Err(CloudError::Answered { .. }) => {
                    has.extend(scopes.iter().map(|s| (*s).to_owned()));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(has)
    }

    fn delete(&self, path: String) -> Fut<'_, ()> {
        async move { self.api(Method::DELETE, &path, None).await.map(|_| ()) }.boxed()
    }

    /// `url`'s status, and the start of what it says: none where nothing
    /// answers.
    async fn get(&self, url: &str) -> Option<(u16, String)> {
        let req = Request::builder()
            .uri(url)
            .body(Full::new(Bytes::new()))
            .ok()?;
        let resp = tokio::time::timeout(Duration::from_secs(10), self.client.request(req))
            .await
            .ok()?
            .ok()?;
        let status = resp.status().as_u16();
        // a line at most is wanted, and the rest never read
        let first = tokio::time::timeout(Duration::from_secs(5), resp.into_body().frame()).await;
        let body = match first {
            Ok(Some(Ok(f))) => f
                .data_ref()
                .map(|d| String::from_utf8_lossy(&d[..d.len().min(200)]).into_owned())
                .unwrap_or_default(),
            _ => String::new(),
        };
        Some((status, body))
    }
}

fn s3<'a>(endpoint: &'a str, region: &'a str, key: &'a (String, String)) -> crate::spaces::S3<'a> {
    crate::spaces::S3 {
        endpoint,
        region,
        key_id: &key.0,
        secret: &key.1,
    }
}

/// Why Spaces did not do `what`.
fn bucket(e: crate::spaces::BucketError, what: cad_words::Msg) -> CloudError {
    use crate::spaces::BucketError;
    match e {
        BucketError::Taken(why) => CloudError::NameTaken(why),
        BucketError::Refused(status, message) => CloudError::Answered {
            what: what.into(),
            status,
            message,
        },
        BucketError::Unanswered(why) => CloudError::Other(why),
    }
}

/// The system's own words for what went wrong.
fn system(e: impl std::fmt::Display) -> Text {
    Text::verbatim(e.to_string())
}

/// How near a region is from this computer: the quickest of three TCP
/// connections to its Spaces, which every region offered has, none when none
/// connects within three seconds.
pub async fn latency(slug: &str) -> Option<Duration> {
    let host = format!("{slug}.digitaloceanspaces.com:443");
    let mut best: Option<Duration> = None;
    for _ in 0..3 {
        let began = std::time::Instant::now();
        let connected = tokio::time::timeout(
            Duration::from_secs(3),
            tokio::net::TcpStream::connect(host.as_str()),
        )
        .await;
        if let Ok(Ok(_)) = connected {
            let took = began.elapsed();
            best = Some(best.map_or(took, |b| b.min(took)));
        }
    }
    best
}

/// An answer, or none where the token has not the scope: the record is then the
/// user's to add, so its scopes are asked for only where they help.
fn allowed(r: Result<Value, CloudError>) -> Result<Option<Value>, CloudError> {
    match r {
        Err(CloudError::Forbidden(_)) => Ok(None),
        r => r.map(Some),
    }
}

/// The nearest of the account's zones (`/domains`' answer) that holds `domain`,
/// and what it is called there.
fn zone_of(domains: &Value, domain: &str) -> Option<(String, String)> {
    domains["domains"]
        .as_array()?
        .iter()
        .filter_map(|d| d["name"].as_str())
        .filter_map(|z| Some((z.to_owned(), name_in(domain, z)?)))
        .max_by_key(|(z, _)| z.len())
}

/// Where the name's records (`/domains/…/records`' answer) point it, or none
/// where nothing does. What else it may have (a text, a mail server) is left
/// as it is, and does not matter here.
fn points_already(had: &Value, name: &str, ip: &str) -> Option<Pointed> {
    let mut points = had["domain_records"]
        .as_array()?
        .iter()
        .filter(|r| {
            matches!(r["type"].as_str(), Some("A" | "AAAA" | "CNAME"))
                || (r["type"] == "NS" && name != "@")
        })
        .peekable();
    points.peek()?;
    Some(if points.all(|r| r["type"] == "A" && r["data"] == ip) {
        Pointed::Here
    } else {
        Pointed::Elsewhere
    })
}

/// What `domain` is called in the zone `zone`: `@` for the zone itself, none
/// where it is not in it.
fn name_in(domain: &str, zone: &str) -> Option<String> {
    if domain == zone {
        return Some("@".to_owned());
    }
    domain
        .strip_suffix(zone)?
        .strip_suffix('.')
        .map(str::to_owned)
}

/// A new Spaces key's id and secret, from its answer.
fn key_of(v: &Value) -> Result<(String, String), CloudError> {
    let k = &v["key"];
    match (k["access_key"].as_str(), k["secret_key"].as_str()) {
        (Some(id), Some(secret)) => Ok((id.to_owned(), secret.to_owned())),
        _ => Err(CloudError::Other(words::THE_SPACES_KEY_WAS_NOT_SENT.into())),
    }
}

fn web() -> Value {
    json!({ "addresses": ["0.0.0.0/0", "::/0"] })
}

impl Cloud for DigitalOcean {
    fn pace(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn create_database<'a>(&'a self, name: &'a str, region: &'a str) -> Fut<'a, String> {
        async move {
            let body = json!({
                "name": name,
                "engine": "pg",
                "version": crate::choices::DATABASE_VERSION,
                "region": region,
                "size": crate::choices::DATABASE_SIZE,
                "num_nodes": 1,
            });
            let v = self.api(Method::POST, "/databases", Some(body)).await?;
            Ok(v["database"]["id"].as_str().unwrap_or_default().to_owned())
        }
        .boxed()
    }

    fn database_uri<'a>(&'a self, id: &'a str) -> Fut<'a, Option<String>> {
        async move {
            let v = self
                .api(Method::GET, &format!("/databases/{id}"), None)
                .await?;
            let d = &v["database"];
            Ok((d["status"] == "online")
                .then(|| d["connection"]["uri"].as_str().map(str::to_owned))
                .flatten())
        }
        .boxed()
    }

    fn setup_key(&self) -> Fut<'_, (String, String)> {
        async move {
            let body = json!({
                "name": format!("{}-setup", cad_brand::PDM_ID),
                "grants": [{ "bucket": "", "permission": "fullaccess" }],
            });
            let v = self.api(Method::POST, "/spaces/keys", Some(body)).await?;
            key_of(&v)
        }
        .boxed()
    }
    fn setup_keys(&self) -> Fut<'_, Vec<String>> {
        async move {
            let name = format!("{}-setup", cad_brand::PDM_ID);
            let v = self
                .api(Method::GET, "/spaces/keys?per_page=200", None)
                .await?;
            Ok(v["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|k| k["name"].as_str() == Some(name.as_str()))
                .filter_map(|k| k["access_key"].as_str().map(str::to_owned))
                .collect())
        }
        .boxed()
    }
    fn create_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, ()> {
        async move {
            let endpoint = crate::spaces::endpoint(region);
            crate::spaces::create_bucket(&s3(&endpoint, region, key), name)
                .await
                .map_err(|e| bucket(e, words::CREATING_THE_SPACES_BUCKET))
        }
        .boxed()
    }
    fn bucket_key<'a>(&'a self, bucket: &'a str) -> Fut<'a, (String, String)> {
        async move {
            let body = json!({
                "name": format!("{}-server", cad_brand::PDM_ID),
                "grants": [{ "bucket": bucket, "permission": "readwrite" }],
            });
            let v = self.api(Method::POST, "/spaces/keys", Some(body)).await?;
            key_of(&v)
        }
        .boxed()
    }
    fn delete_key<'a>(&'a self, id: &'a str) -> Fut<'a, ()> {
        async move {
            self.api(Method::DELETE, &format!("/spaces/keys/{id}"), None)
                .await
                .map(|_| ())
        }
        .boxed()
    }

    fn reserve_ip<'a>(&'a self, region: &'a str) -> Fut<'a, String> {
        async move {
            let v = self
                .api(
                    Method::POST,
                    "/reserved_ips",
                    Some(json!({ "region": region })),
                )
                .await?;
            Ok(v["reserved_ip"]["ip"]
                .as_str()
                .unwrap_or_default()
                .to_owned())
        }
        .boxed()
    }

    fn create_droplet<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        user_data: &'a str,
    ) -> Fut<'a, u64> {
        async move {
            let body = json!({
                "name": name,
                "region": region,
                "size": crate::choices::SERVER_SIZE,
                "image": crate::choices::IMAGE,
                "user_data": user_data,
            });
            let v = self.api(Method::POST, "/droplets", Some(body)).await?;
            v["droplet"]["id"]
                .as_u64()
                .ok_or_else(|| CloudError::Other(words::THE_SERVERS_ID_WAS_NOT_SENT.into()))
        }
        .boxed()
    }

    fn droplet_active(&self, id: u64) -> Fut<'_, bool> {
        async move {
            let v = self
                .api(Method::GET, &format!("/droplets/{id}"), None)
                .await?;
            Ok(v["droplet"]["status"] == "active")
        }
        .boxed()
    }

    fn assign_ip<'a>(&'a self, ip: &'a str, droplet: u64) -> Fut<'a, ()> {
        async move {
            let body = json!({ "type": "assign", "droplet_id": droplet });
            self.api(
                Method::POST,
                &format!("/reserved_ips/{ip}/actions"),
                Some(body),
            )
            .await?;
            Ok(())
        }
        .boxed()
    }

    fn create_firewall<'a>(&'a self, name: &'a str, droplet: u64) -> Fut<'a, String> {
        async move {
            // a firewall lets through only what a rule names, outbound too:
            // the server must reach the registry, Let's Encrypt and Spaces.
            // "0" is every port, and ICMP's rule must have it too
            let out = |p: &str| json!({ "protocol": p, "ports": "0", "destinations": web() });
            let body = json!({
                "name": name,
                "inbound_rules": [
                    { "protocol": "tcp", "ports": "80", "sources": web() },
                    { "protocol": "tcp", "ports": "443", "sources": web() },
                    { "protocol": "udp", "ports": "443", "sources": web() },
                ],
                "outbound_rules": [out("tcp"), out("udp"), out("icmp")],
                "droplet_ids": [droplet],
            });
            let v = self.api(Method::POST, "/firewalls", Some(body)).await?;
            Ok(v["firewall"]["id"].as_str().unwrap_or_default().to_owned())
        }
        .boxed()
    }

    fn hear<'a>(&'a self, ip: &'a str) -> Fut<'a, Heard> {
        async move {
            Ok(match self.get(&format!("http://{ip}/")).await {
                None => Heard::Nothing,
                Some((_, body)) => Heard::read(&body).unwrap_or(Heard::Up),
            })
        }
        .boxed()
    }

    fn point<'a>(&'a self, domain: &'a str, ip: &'a str) -> Fut<'a, Pointed> {
        async move {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            let Some(v) = allowed(self.api(Method::GET, "/domains?per_page=200", None).await)?
            else {
                return Ok(Pointed::NotOurs);
            };
            let Some((zone, name)) = zone_of(&v, &domain) else {
                return Ok(Pointed::NotOurs);
            };
            let had = self
                .api(
                    Method::GET,
                    &format!("/domains/{zone}/records?name={domain}&per_page=200"),
                    None,
                )
                .await;
            let Some(had) = allowed(had)? else {
                return Ok(Pointed::NotOurs);
            };
            if let Some(p) = points_already(&had, &name, ip) {
                return Ok(p);
            }
            let body = json!({ "type": "A", "name": name, "data": ip, "ttl": 1800 });
            let added = self
                .api(
                    Method::POST,
                    &format!("/domains/{zone}/records"),
                    Some(body),
                )
                .await;
            Ok(match allowed(added)? {
                // with no id it is there, and never this set-up's to delete
                Some(v) => match v["domain_record"]["id"].as_u64() {
                    Some(id) => Pointed::Added(Record { zone, name, id }),
                    None => Pointed::Here,
                },
                None => Pointed::NotOurs,
            })
        }
        .boxed()
    }

    fn resolves_to<'a>(&'a self, domain: &'a str, ip: &'a str) -> Fut<'a, bool> {
        async move {
            let Ok(addrs) = tokio::net::lookup_host((domain, 443)).await else {
                return Ok(false);
            };
            Ok(addrs.into_iter().any(|a| a.ip().to_string() == ip))
        }
        .boxed()
    }

    fn answers_https<'a>(&'a self, address: &'a str) -> Fut<'a, bool> {
        async move {
            let url = format!("{}/v1/hello", address.trim_end_matches('/'));
            Ok(self
                .get(&url)
                .await
                .is_some_and(|(s, _)| (200..300).contains(&s)))
        }
        .boxed()
    }

    fn finds<'a>(&'a self, made: &'a Made) -> Fut<'a, bool> {
        async move {
            let at = [
                made.droplet.map(|id| format!("/droplets/{id}")),
                made.ip.as_ref().map(|ip| format!("/reserved_ips/{ip}")),
                made.firewall.as_ref().map(|id| format!("/firewalls/{id}")),
                made.database.as_ref().map(|id| format!("/databases/{id}")),
                made.record
                    .as_ref()
                    .map(|r| format!("/domains/{}/records/{}", r.zone, r.id)),
            ];
            let mut asked = false;
            for path in at.into_iter().flatten() {
                asked = true;
                match self.api(Method::GET, &path, None).await {
                    Ok(_) => return Ok(true),
                    Err(CloudError::Answered { status: 404, .. }) => {}
                    Err(e) => return Err(e),
                }
            }
            // a bucket alone can be asked for only with a key made for it
            Ok(!asked)
        }
        .boxed()
    }

    fn delete_record<'a>(&'a self, record: &'a Record, ip: &'a str) -> Fut<'a, ()> {
        async move {
            // the one record, never the domain: the same scope allows both
            let path = format!("/domains/{}/records/{}", record.zone, record.id);
            if record.zone.is_empty() || record.id == 0 {
                return Ok(());
            }
            let v = self.api(Method::GET, &path, None).await?;
            let r = &v["domain_record"];
            if r["type"] == "A" && r["name"] == record.name.as_str() && r["data"] == ip {
                self.api(Method::DELETE, &path, None).await?;
            }
            Ok(())
        }
        .boxed()
    }

    fn delete_firewall<'a>(&'a self, id: &'a str) -> Fut<'a, ()> {
        self.delete(format!("/firewalls/{id}"))
    }

    fn detach_ip<'a>(&'a self, ip: &'a str) -> Fut<'a, ()> {
        async move {
            let body = json!({ "type": "unassign" });
            self.api(
                Method::POST,
                &format!("/reserved_ips/{ip}/actions"),
                Some(body),
            )
            .await?;
            for _ in 0..15 {
                let v = self
                    .api(Method::GET, &format!("/reserved_ips/{ip}"), None)
                    .await?;
                if v["reserved_ip"]["droplet"].is_null() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Ok(())
        }
        .boxed()
    }

    fn delete_droplet(&self, id: u64) -> Fut<'_, ()> {
        self.delete(format!("/droplets/{id}"))
    }

    fn droplet_gone(&self, id: u64) -> Fut<'_, bool> {
        async move {
            match self
                .api(Method::GET, &format!("/droplets/{id}"), None)
                .await
            {
                Ok(_) => Ok(false),
                Err(CloudError::Answered { status: 404, .. }) => Ok(true),
                Err(e) => Err(e),
            }
        }
        .boxed()
    }

    fn release_ip<'a>(&'a self, ip: &'a str) -> Fut<'a, bool> {
        async move {
            match self
                .api(Method::DELETE, &format!("/reserved_ips/{ip}"), None)
                .await
            {
                Ok(_) | Err(CloudError::Answered { status: 404, .. }) => Ok(true),
                // it holds on to one for some minutes after its Droplet
                Err(CloudError::Answered {
                    status: 409 | 422 | 429 | 500..=599,
                    ..
                }) => Ok(false),
                Err(e) => Err(e),
            }
        }
        .boxed()
    }

    fn delete_database<'a>(&'a self, id: &'a str) -> Fut<'a, ()> {
        self.delete(format!("/databases/{id}"))
    }

    fn empty_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, usize> {
        async move {
            let endpoint = crate::spaces::endpoint(region);
            crate::spaces::empty_bucket(&s3(&endpoint, region, key), name)
                .await
                .map_err(|e| bucket(e, words::DELETING_THE_SPACES_BUCKET))
        }
        .boxed()
    }

    fn delete_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, bool> {
        async move {
            let endpoint = crate::spaces::endpoint(region);
            crate::spaces::delete_bucket(&s3(&endpoint, region, key), name)
                .await
                .map_err(|e| bucket(e, words::DELETING_THE_SPACES_BUCKET))
        }
        .boxed()
    }
}
