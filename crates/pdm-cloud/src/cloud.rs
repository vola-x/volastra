//! A cloud behind a trait: DigitalOcean's ([`crate::digitalocean`]) or a
//! recorded one ([`Recorded`]) that the harness and the draft run against,
//! so the four steps and the build's progress can be looked at without an
//! account. Besides the cloud's own calls, what this computer sees of the
//! new server (Caddy answering, the name resolving, the certificate) is
//! here too, so a recorded run fakes it alike.

use futures::FutureExt as _;
use futures::future::BoxFuture;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub type Fut<'a, T> = BoxFuture<'a, Result<T, CloudError>>;

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum CloudError {
    #[error("DigitalOcean could not be reached: {0}")]
    Unreachable(String),
    /// The token was refused (401).
    #[error("DigitalOcean refused the token: {0}")]
    Refused(String),
    /// The token lacks the scope of a call (403).
    #[error("The DigitalOcean token does not allow this: {0}")]
    Forbidden(String),
    /// The scopes the token lacks, asked before anything is made.
    #[error("The token is missing these scopes: {0}. Create a new token that has them.")]
    Scopes(String),
    #[error("DigitalOcean responded with {status} to {what}: {message}")]
    Answered {
        what: String,
        status: u16,
        message: String,
    },
    /// A name (a bucket's) is another account's: nothing was made.
    #[error("{0}")]
    NameTaken(String),
    #[error("{0}")]
    Other(String),
}

/// What a build made so far, kept so a retry goes on from it and never
/// makes a second of anything, and kept in Settings so a build the app quit
/// during carries on. Ids only: what is secret (the
/// database's connection string, the bucket key's secret) is kept beside,
/// in memory alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Made {
    pub database: Option<String>,
    pub bucket: Option<String>,
    /// The bucket was asked for and may be made (no answer came yet): it
    /// counts as made until Spaces refuses it.
    pub bucket_asked: bool,
    /// The bucket was made (Spaces answered).
    pub bucket_made: bool,
    /// The key that makes the bucket, its id, kept before it is used: it may
    /// make and delete every bucket in the account, so a build stopped
    /// before it was deleted deletes it as it carries on.
    pub setup_key_id: Option<String>,
    /// The server's key for the bucket, its id: deleted when a build that
    /// carries on makes another, since its secret was never kept.
    pub bucket_key_id: Option<String>,
    pub ip: Option<String>,
    pub droplet: Option<u64>,
    /// The IP assigned to the Droplet.
    pub assigned: bool,
    pub firewall: Option<String>,
}

impl Made {
    /// Whether anything may be in the account: a bucket's name chosen and
    /// never asked for, or refused, is nothing.
    pub fn anything(&self) -> bool {
        let mut m = self.clone();
        if !(m.bucket_asked || m.bucket_made) {
            m.bucket = None;
        }
        m != Made::default()
    }
}

pub trait Cloud: Send + Sync {
    /// How often a wait asks again.
    fn pace(&self) -> Duration;
    /// A managed PostgreSQL cluster, its id.
    fn create_database<'a>(&'a self, name: &'a str, region: &'a str) -> Fut<'a, String>;
    /// Its connection string once it is online, else none yet.
    fn database_uri<'a>(&'a self, id: &'a str) -> Fut<'a, Option<String>>;
    /// A key that may make buckets, to make one with: its id and secret.
    fn setup_key(&self) -> Fut<'_, (String, String)>;
    /// The ids of the keys named as [`Cloud::setup_key`] names them: one a
    /// stopped build left whose id was never kept.
    fn setup_keys(&self) -> Fut<'_, Vec<String>>;
    /// A Spaces bucket named `name`, made with the key `key` (id, secret).
    fn create_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, ()>;
    /// A key for `bucket` alone, to read and write it: its id and secret.
    fn bucket_key<'a>(&'a self, bucket: &'a str) -> Fut<'a, (String, String)>;
    /// Deletes the Spaces key `id`.
    fn delete_key<'a>(&'a self, id: &'a str) -> Fut<'a, ()>;
    /// An IP address reserved to the region.
    fn reserve_ip<'a>(&'a self, region: &'a str) -> Fut<'a, String>;
    /// A Droplet running `user_data` as it first starts, its id.
    fn create_droplet<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        user_data: &'a str,
    ) -> Fut<'a, u64>;
    /// Whether it is running.
    fn droplet_active(&self, id: u64) -> Fut<'_, bool>;
    fn assign_ip<'a>(&'a self, ip: &'a str, droplet: u64) -> Fut<'a, ()>;
    /// A firewall letting in 80 and 443 alone, applied to the Droplet.
    fn create_firewall<'a>(&'a self, name: &'a str, droplet: u64) -> Fut<'a, String>;
    /// Caddy answers on the IP's port 80.
    fn answers_http<'a>(&'a self, ip: &'a str) -> Fut<'a, bool>;
    /// The name resolves to the IP, as this computer's resolver sees it.
    fn resolves_to<'a>(&'a self, domain: &'a str, ip: &'a str) -> Fut<'a, bool>;
    /// The address answers over https with a certificate this computer
    /// trusts.
    fn answers_https<'a>(&'a self, address: &'a str) -> Fut<'a, bool>;
}

/// A recorded cloud: each call answers as DigitalOcean would, after a
/// while, so a build runs through on this computer with nothing made. The
/// name resolves only once [`Recorded::point`] is called (the harness's
/// `debug.pdm_cloud {"dns": true}`), as the user's record would.
pub struct Recorded {
    began: Instant,
    /// Seconds each kind of wait takes.
    take: f32,
    pointed: Mutex<bool>,
    /// The next wait for Caddy fails once, to look at a failure and Retry.
    fail: Mutex<bool>,
}

impl Recorded {
    /// A run whose waits take about `take` seconds each.
    pub fn new(take: f32) -> Recorded {
        Recorded {
            began: Instant::now(),
            take,
            pointed: Mutex::new(false),
            fail: Mutex::new(false),
        }
    }

    /// The next wait for the server to answer fails, once.
    pub fn fail_once(&self) {
        if let Ok(mut f) = self.fail.lock() {
            *f = true;
        }
    }

    /// Whether a build waits for the DNS record now.
    pub fn pointed(&self) -> bool {
        self.pointed.lock().map(|p| *p).unwrap_or(false)
    }

    /// The user's DNS record is in place.
    pub fn point(&self) {
        if let Ok(mut p) = self.pointed.lock() {
            *p = true;
        }
    }

    fn after(&self, n: f32) -> bool {
        self.began.elapsed().as_secs_f32() > self.take * n
    }

    fn call<T: Send + 'static>(&self, v: T) -> Fut<'_, T> {
        let wait = Duration::from_secs_f32(self.take / 3.);
        async move {
            tokio::time::sleep(wait).await;
            Ok(v)
        }
        .boxed()
    }
}

impl Cloud for Recorded {
    fn pace(&self) -> Duration {
        Duration::from_secs_f32((self.take / 6.).max(0.05))
    }
    fn create_database<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, String> {
        self.call("9cc10173-e9ea-4176-9dbc-a4cee4c4ff30".to_owned())
    }
    fn database_uri<'a>(&'a self, _: &'a str) -> Fut<'a, Option<String>> {
        let uri = self.after(2.).then(|| {
            "postgres://doadmin:recorded@db.example:25060/defaultdb?sslmode=require".to_owned()
        });
        self.call(uri)
    }
    fn setup_key(&self) -> Fut<'_, (String, String)> {
        self.call(("DO00RECORDEDSETUP".to_owned(), "recorded-secret".to_owned()))
    }
    fn setup_keys(&self) -> Fut<'_, Vec<String>> {
        self.call(Vec::new())
    }
    fn create_bucket<'a>(&'a self, _: &'a str, _: &'a str, _: &'a (String, String)) -> Fut<'a, ()> {
        self.call(())
    }
    fn bucket_key<'a>(&'a self, _: &'a str) -> Fut<'a, (String, String)> {
        self.call(("DO00RECORDED".to_owned(), "recorded-secret".to_owned()))
    }
    fn delete_key<'a>(&'a self, _: &'a str) -> Fut<'a, ()> {
        self.call(())
    }
    fn reserve_ip<'a>(&'a self, _: &'a str) -> Fut<'a, String> {
        // the documentation's range (RFC 5737), never a real address
        self.call("203.0.113.48".to_owned())
    }
    fn create_droplet<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, u64> {
        self.call(3_164_444)
    }
    fn droplet_active(&self, _: u64) -> Fut<'_, bool> {
        let v = self.after(1.);
        self.call(v)
    }
    fn assign_ip<'a>(&'a self, _: &'a str, _: u64) -> Fut<'a, ()> {
        self.call(())
    }
    fn create_firewall<'a>(&'a self, _: &'a str, _: u64) -> Fut<'a, String> {
        self.call("bb4b2611-3d72-467b-8602-280330ecd65c".to_owned())
    }
    fn answers_http<'a>(&'a self, _: &'a str) -> Fut<'a, bool> {
        let failing = self
            .fail
            .lock()
            .map(|mut f| std::mem::take(&mut *f))
            .unwrap_or(false);
        if failing {
            return async {
                Err(CloudError::Other(
                    "the server did not start answering (recorded)".into(),
                ))
            }
            .boxed();
        }
        let v = self.after(3.);
        self.call(v)
    }
    fn resolves_to<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, bool> {
        let v = self.pointed.lock().map(|p| *p).unwrap_or(false);
        self.call(v)
    }
    fn answers_https<'a>(&'a self, _: &'a str) -> Fut<'a, bool> {
        self.call(true)
    }
}
