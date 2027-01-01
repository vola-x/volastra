//! A cloud behind a trait: DigitalOcean's ([`crate::digitalocean`]) or a
//! recorded one ([`Recorded`]) that the harness and the draft run against,
//! so the four steps and the build's progress can be looked at without an
//! account. Besides the cloud's own calls, what this computer sees of the
//! new server (Caddy answering, the name resolving, the certificate) is
//! here too, so a recorded run fakes it alike.

use crate::plan::Part;
use cad_words::Text;
use cad_words::pdm_cloud::cloud as words;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub type Fut<'a, T> = BoxFuture<'a, Result<T, CloudError>>;

/// Why a call came to nothing. What DigitalOcean and the system say is in
/// their own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudError {
    Unreachable(Text),
    /// The token was refused (401).
    Refused(String),
    /// The token lacks the scope of a call (403).
    Forbidden(String),
    Answered {
        what: Text,
        status: u16,
        message: String,
    },
    /// A name (a bucket's) is another account's: nothing was made.
    NameTaken(Text),
    Other(Text),
}

impl CloudError {
    /// What the user reads.
    pub fn text(&self) -> Text {
        match self {
            CloudError::Unreachable(why) => words::digitalocean_could_not_be_reached(why.clone()),
            CloudError::Refused(why) => words::digitalocean_refused_the_token(why),
            CloudError::Forbidden(why) => words::the_token_does_not_allow_this(why),
            CloudError::Answered {
                what,
                status,
                message,
            } => words::digitalocean_responded_with(message, status, what.clone()),
            CloudError::NameTaken(why) | CloudError::Other(why) => why.clone(),
        }
    }
}

/// For a log line, which is English.
impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text().english())
    }
}

impl std::error::Error for CloudError {}

/// Whether the domain points at the new server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointed {
    /// Its record was added in the account.
    Added(Record),
    /// Its record was in the account before.
    Here,
    /// Its DNS is not in the account, or the token may not change it.
    NotOurs,
    /// Its name has a record already, for something else.
    Elsewhere,
}

/// What a new server says on port 80 while it is set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Nothing: it is starting up, or changing over to Caddy.
    Nothing,
    /// The first-boot script is on this part.
    Setup(Part),
    /// The first-boot script stopped on this part.
    Stopped(Part),
    /// Caddy answers: the compose is up.
    Up,
}

impl Heard {
    /// The first-boot script's page (`first_boot`), if `body` is one:
    /// `imbrex-setup download 2 4`, `imbrex-setup stopped database`.
    pub fn read(body: &str) -> Option<Heard> {
        let mut words = body
            .strip_prefix(crate::first_boot::PAGE)?
            .split_whitespace();
        let mut word = words.next()?;
        let stopped = word == "stopped";
        if stopped {
            word = words.next()?;
        }
        let mut number = || words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let part = match word {
            "download" => Part::Download {
                done: number(),
                of: number(),
            },
            "database" => Part::Database,
            "program" => Part::Program,
            "name" => Part::Name,
            _ => Part::StartUp,
        };
        Some(if stopped {
            Heard::Stopped(part)
        } else {
            Heard::Setup(part)
        })
    }
}

/// A DNS record added in the account: which one, and what its name is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Record {
    /// The account's domain it is in (`example.com`).
    pub zone: String,
    /// What it is called there (`imbrex`; `@` for the domain itself).
    pub name: String,
    pub id: u64,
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
    /// The DNS record, where this added it: one that was there before, or that
    /// the user added, is never this set-up's to delete.
    pub record: Option<Record>,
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
    /// What the new server says on the IP's port 80.
    fn hear<'a>(&'a self, ip: &'a str) -> Fut<'a, Heard>;
    /// Points `domain` at the IP, where its DNS is in the account and the
    /// token may change it. A record that is there already is never changed.
    fn point<'a>(&'a self, domain: &'a str, ip: &'a str) -> Fut<'a, Pointed>;
    /// The name resolves to the IP, as this computer's resolver sees it.
    fn resolves_to<'a>(&'a self, domain: &'a str, ip: &'a str) -> Fut<'a, bool>;
    /// The address answers over https with a certificate this computer
    /// trusts.
    fn answers_https<'a>(&'a self, address: &'a str) -> Fut<'a, bool>;

    // Deleting ([`crate::delete`]). One that is not there is 404.

    /// Whether anything of `made` is in the token's account.
    fn finds<'a>(&'a self, made: &'a Made) -> Fut<'a, bool>;
    /// Deletes the record, if it is still the one that was added: an A record
    /// of its name that points to `ip`. One changed since is the user's.
    fn delete_record<'a>(&'a self, record: &'a Record, ip: &'a str) -> Fut<'a, ()>;
    fn delete_firewall<'a>(&'a self, id: &'a str) -> Fut<'a, ()>;
    /// Detaches the IP from its Droplet, and waits until it is.
    fn detach_ip<'a>(&'a self, ip: &'a str) -> Fut<'a, ()>;
    fn delete_droplet(&self, id: u64) -> Fut<'_, ()>;
    fn droplet_gone(&self, id: u64) -> Fut<'_, bool>;
    /// Gives the IP back: false while DigitalOcean still holds on to it.
    fn release_ip<'a>(&'a self, ip: &'a str) -> Fut<'a, bool>;
    fn delete_database<'a>(&'a self, id: &'a str) -> Fut<'a, ()>;
    /// Deletes up to a thousand of the bucket's files: how many.
    fn empty_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, usize>;
    /// Deletes the bucket: false while it has files in it.
    fn delete_bucket<'a>(
        &'a self,
        name: &'a str,
        region: &'a str,
        key: &'a (String, String),
    ) -> Fut<'a, bool>;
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
    /// How often the server still says it stopped, until its next try.
    stopped: Mutex<u32>,
    /// When the new server was first listened to.
    heard: Mutex<Option<Instant>>,
    /// How often the address was asked to be released.
    releasing: Mutex<u32>,
}

/// What a token may do in the recorded cloud: all that any choice needs.
pub const RECORDED_SCOPES: &[&str] = &[
    "droplet:create",
    "droplet:read",
    "droplet:delete",
    "reserved_ip:create",
    "reserved_ip:read",
    "reserved_ip:update",
    "reserved_ip:delete",
    "firewall:create",
    "firewall:read",
    "firewall:delete",
    "database:create",
    "database:read",
    "database:delete",
    "spaces_key:create_credentials",
    "spaces_key:read",
    "spaces_key:delete",
    "domain:create",
    "domain:read",
    "domain:update",
    "domain:delete",
];

impl Recorded {
    /// A run whose waits take about `take` seconds each.
    pub fn new(take: f32) -> Recorded {
        Recorded {
            began: Instant::now(),
            take,
            pointed: Mutex::new(false),
            fail: Mutex::new(false),
            stopped: Mutex::new(0),
            heard: Mutex::new(None),
            releasing: Mutex::new(0),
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
    fn hear<'a>(&'a self, _: &'a str) -> Fut<'a, Heard> {
        let failing = self
            .fail
            .lock()
            .map(|mut f| std::mem::take(&mut *f))
            .unwrap_or(false);
        let still = self.stopped.lock().is_ok_and(|mut n| {
            let still = failing || *n > 0;
            *n = if failing { 3 } else { n.saturating_sub(1) };
            still
        });
        if still {
            return self.call(Heard::Stopped(Part::Download { done: 2, of: 4 }));
        }
        let since = self
            .heard
            .lock()
            .map(|mut h| h.get_or_insert_with(Instant::now).elapsed())
            .unwrap_or_default();
        self.call(match (since.as_secs_f32() / self.take * 2.) as u8 {
            0 => Heard::Nothing,
            1 => Heard::Setup(Part::Download { done: 0, of: 0 }),
            n @ 2..=6 => Heard::Setup(Part::Download { done: n - 2, of: 4 }),
            7 => Heard::Setup(Part::Database),
            8 => Heard::Setup(Part::Program),
            _ if !self.pointed() => Heard::Setup(Part::Name),
            _ => Heard::Up,
        })
    }
    /// A domain of `example.org` is in the recorded account, one of
    /// `example.net` points somewhere else, and any other is not there.
    fn point<'a>(&'a self, domain: &'a str, _: &'a str) -> Fut<'a, Pointed> {
        let r = if domain.ends_with("example.org") {
            Recorded::point(self);
            let (name, zone) = domain.split_once('.').unwrap_or(("@", domain));
            Pointed::Added(Record {
                zone: zone.to_owned(),
                name: name.to_owned(),
                id: 28_448_429,
            })
        } else if domain.ends_with("example.net") {
            Pointed::Elsewhere
        } else {
            Pointed::NotOurs
        };
        self.call(r)
    }
    fn resolves_to<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, bool> {
        let v = self.pointed.lock().map(|p| *p).unwrap_or(false);
        self.call(v)
    }
    fn answers_https<'a>(&'a self, _: &'a str) -> Fut<'a, bool> {
        self.call(true)
    }

    fn finds<'a>(&'a self, _: &'a Made) -> Fut<'a, bool> {
        self.call(true)
    }
    fn delete_record<'a>(&'a self, _: &'a Record, _: &'a str) -> Fut<'a, ()> {
        self.call(())
    }
    fn delete_firewall<'a>(&'a self, _: &'a str) -> Fut<'a, ()> {
        self.call(())
    }
    fn detach_ip<'a>(&'a self, _: &'a str) -> Fut<'a, ()> {
        self.call(())
    }
    fn delete_droplet(&self, _: u64) -> Fut<'_, ()> {
        let failing = self
            .fail
            .lock()
            .map(|mut f| std::mem::take(&mut *f))
            .unwrap_or(false);
        if failing {
            return async {
                Err(CloudError::Forbidden(
                    "You are missing the required permission droplet:delete.".into(),
                ))
            }
            .boxed();
        }
        self.call(())
    }
    fn droplet_gone(&self, _: u64) -> Fut<'_, bool> {
        self.call(true)
    }
    fn release_ip<'a>(&'a self, _: &'a str) -> Fut<'a, bool> {
        let n = self.releasing.lock().map_or(0, |mut n| {
            *n += 1;
            *n
        });
        self.call(n > 6)
    }
    fn delete_database<'a>(&'a self, _: &'a str) -> Fut<'a, ()> {
        self.call(())
    }
    fn empty_bucket<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a (String, String),
    ) -> Fut<'a, usize> {
        self.call(0)
    }
    fn delete_bucket<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a (String, String),
    ) -> Fut<'a, bool> {
        self.call(true)
    }
}
