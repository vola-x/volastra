//! The S3 server on the install's own machine (Garage in the compose; the
//! developer's one Droplet): made ready through its admin
//! API as the server starts, so `docker compose up -d` is the whole install.
//! Each step is done only when it is not done already, so every start
//! goes through them: the machine's place in the layout, the server's key
//! (the one `.env` holds), the bucket, and the key's right to it.
//!
//! Written against Garage v2's admin API as it answered (`dxflrs/garage:
//! v2.2.0`): `GetClusterStatus`, `GetClusterLayout`, `UpdateClusterLayout`,
//! `ApplyClusterLayout`, `GetKeyInfo`, `ImportKey`, `GetBucketInfo`,
//! `CreateBucket`, `AllowBucketKey`.

use axum::body::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long Garage has to answer at all, as the compose starts together.
const STARTING: Duration = Duration::from_secs(90);
/// The capacity given when Garage does not say how big its disk is. With
/// one machine it only spreads the data over itself: no limit.
const CAPACITY: u64 = 100_000_000_000;

#[derive(Debug, thiserror::Error)]
pub enum GarageError {
    #[error("the store on this machine could not be reached at {0}: {1}")]
    Unreachable(String, String),
    #[error("the store on this machine responded with {status} to {what}: {body}")]
    Answered {
        what: &'static str,
        status: u16,
        body: String,
    },
}

/// What the server needs ready: from `IMBREX_STORE_ADMIN`,
/// `_STORE_ADMIN_TOKEN`, and the store's bucket and key.
pub struct Ready<'a> {
    /// `http://store:3903`.
    pub admin: &'a str,
    pub token: &'a str,
    pub bucket: &'a str,
    pub key_id: &'a str,
    pub secret: &'a str,
}

struct Admin<'a> {
    base: &'a str,
    token: &'a str,
    client: Client<HttpConnector, Full<Bytes>>,
}

impl Admin<'_> {
    async fn call(
        &self,
        method: Method,
        what: &'static str,
        query: &str,
        body: Option<Value>,
    ) -> Result<(StatusCode, Value), GarageError> {
        let uri = format!("{}/v2/{what}{query}", self.base.trim_end_matches('/'));
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let req = Request::builder()
            .method(method)
            .uri(&uri)
            .header("authorization", format!("Bearer {}", self.token))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(body)))
            .map_err(|e| GarageError::Unreachable(uri.clone(), e.to_string()))?;
        let resp = tokio::time::timeout(Duration::from_secs(20), self.client.request(req))
            .await
            .map_err(|_| GarageError::Unreachable(uri.clone(), "no answer in time".into()))?
            .map_err(|e| GarageError::Unreachable(uri.clone(), e.to_string()))?;
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| GarageError::Unreachable(uri.clone(), e.to_string()))?
            .to_bytes();
        Ok((
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    /// The call, which must succeed.
    async fn ok(
        &self,
        method: Method,
        what: &'static str,
        query: &str,
        body: Option<Value>,
    ) -> Result<Value, GarageError> {
        let (status, v) = self.call(method, what, query, body).await?;
        if !status.is_success() {
            return Err(answered(what, status, &v));
        }
        Ok(v)
    }
}

fn answered(what: &'static str, status: StatusCode, v: &Value) -> GarageError {
    GarageError::Answered {
        what,
        status: status.as_u16(),
        body: v
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| v.to_string()),
    }
}

/// Makes the store on this machine ready for the server, waiting for it to
/// start first.
pub async fn ready(r: &Ready<'_>) -> Result<(), GarageError> {
    let a = Admin {
        base: r.admin,
        token: r.token,
        client: Client::builder(TokioExecutor::new()).build_http(),
    };
    // Garage starts with the compose: asked until it answers
    let began = Instant::now();
    let status = loop {
        match a.ok(Method::GET, "GetClusterStatus", "", None).await {
            Ok(s) => break s,
            Err(e) if began.elapsed() > STARTING => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    };
    // the machine's place in the layout, once
    let node = status["nodes"].get(0).cloned().unwrap_or(Value::Null);
    if node["role"].is_null() {
        let id = node["id"].as_str().unwrap_or_default().to_owned();
        let capacity = node["dataPartition"]["available"]
            .as_u64()
            .filter(|c| *c > 0)
            .unwrap_or(CAPACITY);
        let layout = a.ok(Method::GET, "GetClusterLayout", "", None).await?;
        let staged = layout["stagedRoleChanges"]
            .as_array()
            .is_some_and(|s| !s.is_empty());
        if !staged {
            let roles = json!({ "roles": [
                { "id": id, "zone": "here", "capacity": capacity, "tags": [] }
            ] });
            a.ok(Method::POST, "UpdateClusterLayout", "", Some(roles))
                .await?;
        }
        let version = layout["version"].as_u64().unwrap_or(0) + 1;
        a.ok(
            Method::POST,
            "ApplyClusterLayout",
            "",
            Some(json!({ "version": version })),
        )
        .await?;
        log::info!("the store on this machine: laid out on its disk");
    }
    // the server's key, the one .env holds
    let (status, _) = a
        .call(
            Method::GET,
            "GetKeyInfo",
            &format!("?id={}", r.key_id),
            None,
        )
        .await?;
    if !status.is_success() {
        let key = json!({ "accessKeyId": r.key_id, "secretAccessKey": r.secret, "name": "server" });
        let (status, v) = a.call(Method::POST, "ImportKey", "", Some(key)).await?;
        if !status.is_success() && status != StatusCode::CONFLICT {
            return Err(answered("ImportKey", status, &v));
        }
    }
    // the bucket
    let (status, v) = a
        .call(
            Method::GET,
            "GetBucketInfo",
            &format!("?globalAlias={}", r.bucket),
            None,
        )
        .await?;
    let bucket = if status.is_success() {
        v
    } else if status == StatusCode::NOT_FOUND {
        log::info!("the store on this machine: bucket {} made", r.bucket);
        a.ok(
            Method::POST,
            "CreateBucket",
            "",
            Some(json!({ "globalAlias": r.bucket })),
        )
        .await?
    } else {
        return Err(answered("GetBucketInfo", status, &v));
    };
    let id = bucket["id"].as_str().unwrap_or_default().to_owned();
    // the key's right to it: read and write, never the bucket's settings
    let has = bucket["keys"].as_array().is_some_and(|ks| {
        ks.iter().any(|k| {
            k["accessKeyId"] == r.key_id
                && k["permissions"]["read"] == true
                && k["permissions"]["write"] == true
        })
    });
    if !has {
        let allow = json!({
            "bucketId": id,
            "accessKeyId": r.key_id,
            "permissions": { "read": true, "write": true, "owner": false },
        });
        a.ok(Method::POST, "AllowBucketKey", "", Some(allow))
            .await?;
    }
    Ok(())
}
