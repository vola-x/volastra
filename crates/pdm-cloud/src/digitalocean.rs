//! DigitalOcean's API (`https://api.digitalocean.com/v2`), written from its
//! reference (read on [`crate::choices::CHECKED`]): not called yet: Build It
//! runs the recorded cloud.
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
//!   Untried, as the rest.

use crate::cloud::{Cloud, CloudError, Fut};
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
        let what = format!("{method} {path}");
        let req = Request::builder()
            .method(method)
            .uri(format!("{API}{path}"))
            .header("authorization", format!("Bearer {}", self.token))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                body.map(|b| b.to_string()).unwrap_or_default(),
            )))
            .map_err(|e| CloudError::Other(e.to_string()))?;
        let resp = tokio::time::timeout(Duration::from_secs(30), self.client.request(req))
            .await
            .map_err(|_| CloudError::Unreachable(format!("{what} took too long to respond")))?
            .map_err(|e| CloudError::Unreachable(e.to_string()))?;
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| CloudError::Unreachable(e.to_string()))?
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
            401 | 403 => Err(CloudError::Refused(message())),
            s => Err(CloudError::Answered {
                what,
                status: s,
                message: message(),
            }),
        }
    }

    /// The account the token is for: a check of the token at Next.
    pub async fn account(&self) -> Result<String, CloudError> {
        let v = self.api(Method::GET, "/account", None).await?;
        Ok(v["account"]["email"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }

    /// Plain http to `url`: whether anything answers at all.
    async fn get(&self, url: &str) -> Result<u16, String> {
        let req = Request::builder()
            .uri(url)
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let resp = tokio::time::timeout(Duration::from_secs(10), self.client.request(req))
            .await
            .map_err(|_| "the server took too long to respond".to_owned())?
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }
}

/// How near a region is from this computer: the quickest of three TCP
/// connections to its speed test host (`speedtest-<slug>.digitalocean.com`,
/// port 443), none when none connects within three seconds. DigitalOcean
/// publishes those hosts for this; not yet tried, and not called before the
/// developer says (the app's `MEASURE`).
pub async fn latency(slug: &str) -> Option<Duration> {
    let host = format!("speedtest-{slug}.digitalocean.com:443");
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

/// A new Spaces key's id and secret, from its answer.
fn key_of(v: &Value) -> Result<(String, String), CloudError> {
    let k = &v["key"];
    match (k["access_key"].as_str(), k["secret_key"].as_str()) {
        (Some(id), Some(secret)) => Ok((id.to_owned(), secret.to_owned())),
        _ => Err(CloudError::Other(
            "DigitalOcean did not send the new Spaces key".into(),
        )),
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
            crate::spaces::create_bucket(
                &crate::spaces::S3 {
                    endpoint: &endpoint,
                    region,
                    key_id: &key.0,
                    secret: &key.1,
                },
                name,
            )
            .await
            .map_err(|e| match e {
                crate::spaces::BucketError::Taken(why) => CloudError::NameTaken(why),
                crate::spaces::BucketError::Refused(status, message) => CloudError::Answered {
                    what: "creating the Spaces bucket".into(),
                    status,
                    message,
                },
                crate::spaces::BucketError::Unanswered(why) => CloudError::Unreachable(why),
            })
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
            v["droplet"]["id"].as_u64().ok_or_else(|| {
                CloudError::Other("DigitalOcean did not send the id of the new server".into())
            })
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
            // `"ports": "all"` is as DigitalOcean's console writes it, not
            // read in its reference: to be tried
            let out = |p: &str| json!({ "protocol": p, "ports": "all", "destinations": web() });
            let body = json!({
                "name": name,
                "inbound_rules": [
                    { "protocol": "tcp", "ports": "80", "sources": web() },
                    { "protocol": "tcp", "ports": "443", "sources": web() },
                    { "protocol": "udp", "ports": "443", "sources": web() },
                ],
                "outbound_rules": [out("tcp"), out("udp"), { "protocol": "icmp", "destinations": web() }],
                "droplet_ids": [droplet],
            });
            let v = self.api(Method::POST, "/firewalls", Some(body)).await?;
            Ok(v["firewall"]["id"].as_str().unwrap_or_default().to_owned())
        }
        .boxed()
    }

    fn answers_http<'a>(&'a self, ip: &'a str) -> Fut<'a, bool> {
        async move { Ok(self.get(&format!("http://{ip}/")).await.is_ok()) }.boxed()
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
            Ok(self.get(&url).await.is_ok_and(|s| (200..300).contains(&s)))
        }
        .boxed()
    }
}
