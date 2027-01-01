//! The plan run against a cloud. Each step does only what [`Made`] says is
//! not done, so a retry after a failure, after the window was closed, or
//! after the app was quit (the app keeps [`Made`] in Settings and gives it
//! back) goes on from where it stopped and never makes a second server.
//!
//! The run ends once the address answers over https; Create your account
//! and Sign in are the app's own calls, as Set Up on This Computer makes
//! them, and it marks them here.

use crate::choices::{Choices, Database, Files};
use crate::cloud::{Cloud, CloudError, Heard, Made, Pointed};
use crate::first_boot::{self, Secrets};
use crate::plan::{Part, Step, StepKind, plan};
use cad_brand::PDM_ID;
use cad_words::Text;
use cad_words::pdm_cloud::run as words;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum StepState {
    Waiting,
    Running {
        since: Instant,
    },
    Done {
        took: Duration,
    },
    /// Waits for the user: the DNS record.
    NeedsYou {
        since: Instant,
    },
    Failed(Text),
}

/// A build as it stands, shared with the app, which draws it.
#[derive(Clone, Debug)]
pub struct Build {
    pub steps: Vec<(Step, StepState)>,
    pub made: Made,
    /// What is secret of what was made, never written anywhere.
    pub database_uri: Option<String>,
    pub bucket_key: Option<(String, String)>,
    /// The address the server answers at once it is up.
    pub address: Option<String>,
    pub running: bool,
    /// The part of the step under way that is being done, where it has parts.
    pub now: Option<Part>,
    /// The domain has a record for something else, which is the user's to
    /// change.
    pub elsewhere: bool,
}

impl Build {
    pub fn new(c: &Choices) -> Build {
        Build {
            steps: plan(c)
                .into_iter()
                .map(|s| (s, StepState::Waiting))
                .collect(),
            made: Made::default(),
            database_uri: None,
            bucket_key: None,
            address: None,
            running: false,
            now: None,
            elsewhere: false,
        }
    }

    /// Set Up on This Computer's build (`here`).
    pub fn here() -> Build {
        Build {
            steps: crate::plan::plan_here()
                .into_iter()
                .map(|s| (s, StepState::Waiting))
                .collect(),
            made: Made::default(),
            database_uri: None,
            bucket_key: None,
            address: None,
            running: false,
            now: None,
            elsewhere: false,
        }
    }

    /// The step of `kind`'s state.
    pub fn state(&self, kind: StepKind) -> Option<&StepState> {
        self.steps
            .iter()
            .find(|(s, _)| s.kind == kind)
            .map(|(_, st)| st)
    }

    /// Sets the step of `kind`'s state.
    pub fn set(&mut self, kind: StepKind, state: StepState) {
        if let Some((_, st)) = self.steps.iter_mut().find(|(s, _)| s.kind == kind) {
            *st = state;
        }
    }

    /// Whether every step to `kind` is done.
    pub fn done(&self, kind: StepKind) -> bool {
        matches!(self.state(kind), Some(StepState::Done { .. }))
    }

    /// The step that failed, and why.
    pub fn failed(&self) -> Option<(&Step, &Text)> {
        self.steps.iter().find_map(|(s, st)| match st {
            StepState::Failed(why) => Some((s, why)),
            _ => None,
        })
    }
}

/// What the run needs that the choices do not hold.
pub struct Given {
    pub image: String,
    pub pull: Option<(String, String, String)>,
    pub setup_secret: String,
}

/// The longest each wait goes on before it fails, in the cloud's paces.
const GIVE_UP: u32 = 360;

/// How long a record added in the account may take to be found by the server.
const FOUND_WITHIN: Duration = Duration::from_secs(90);

/// How long a retry lets the server say it stopped: until its script's next
/// try has begun.
const TRIES_AGAIN_WITHIN: Duration = Duration::from_secs(first_boot::AGAIN + 40);

/// The first-boot script stopped on `part`.
fn stopped(part: Part) -> CloudError {
    CloudError::Other(words::setup_stopped(&match part {
        Part::Download { .. } => "download",
        Part::Database => "database",
        Part::Program => "program",
        Part::Name => "name",
        _ => "other",
    }))
}

fn lock(b: &Arc<Mutex<Build>>) -> std::sync::MutexGuard<'_, Build> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

/// Deletes the key that made the bucket. Its id is forgotten once it is
/// gone, and kept while it is not, so Retry, or a build that carries on,
/// deletes it.
async fn delete_setup_key(
    cloud: &dyn Cloud,
    build: &Arc<Mutex<Build>>,
    id: &str,
) -> Result<(), CloudError> {
    drop_key(cloud, id).await?;
    lock(build).made.setup_key_id = None;
    Ok(())
}

/// Deletes the Spaces key `id`, trying three times; one already gone is as
/// good as deleted.
pub(crate) async fn drop_key(cloud: &dyn Cloud, id: &str) -> Result<(), CloudError> {
    let mut last = None;
    for n in 0..3 {
        if n > 0 {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        match cloud.delete_key(id).await {
            Ok(()) | Err(CloudError::Answered { status: 404, .. }) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    log::warn!("the Spaces key {id} was not deleted: {last:?}");
    Err(CloudError::Other(
        words::THE_TEMPORARY_KEY_COULD_NOT_BE_DELETED.into(),
    ))
}

/// Runs the plan to the certificate, from where `build` stands; the
/// address once it answers over https.
pub async fn run(
    cloud: &dyn Cloud,
    c: &Choices,
    given: &Given,
    build: Arc<Mutex<Build>>,
) -> Result<String, CloudError> {
    lock(&build).running = true;
    let r = steps(cloud, c, given, &build).await;
    let mut b = lock(&build);
    b.running = false;
    if let Err(e) = &r {
        // the step that was running failed: the record waits for the user
        // beside it, and only fails where nothing else runs
        let running = [true, false].into_iter().find_map(|runs| {
            b.steps
                .iter()
                .find(|(_, st)| match st {
                    StepState::Running { .. } => runs,
                    StepState::NeedsYou { .. } => !runs,
                    _ => false,
                })
                .map(|(s, _)| s.kind)
        });
        if let Some(k) = running {
            b.set(k, StepState::Failed(e.text()));
        }
        // nothing waits any more: Retry asks for the record again
        for (_, st) in &mut b.steps {
            if matches!(st, StepState::NeedsYou { .. }) {
                *st = StepState::Waiting;
            }
        }
    }
    r
}

async fn steps(
    cloud: &dyn Cloud,
    c: &Choices,
    given: &Given,
    build: &Arc<Mutex<Build>>,
) -> Result<String, CloudError> {
    let name = PDM_ID;
    let region = c.region.slug;
    // a server made by an earlier run: that it stopped may be the old news
    let mut stop_is_new = lock(build).made.droplet.is_none();
    let begin = |kind| {
        let mut b = lock(build);
        if b.done(kind) {
            return None;
        }
        let since = Instant::now();
        b.set(kind, StepState::Running { since });
        Some(since)
    };
    let now = |part| lock(build).now = Some(part);
    let end = |kind, since: Instant| {
        lock(build).now = None;
        lock(build).set(
            kind,
            StepState::Done {
                took: since.elapsed(),
            },
        )
    };

    if c.database == Database::Managed
        && let Some(since) = begin(StepKind::Database)
    {
        let had = lock(build).made.database.clone();
        let id = match had {
            Some(id) => id,
            None => {
                let id = cloud.create_database(name, region).await?;
                lock(build).made.database = Some(id.clone());
                id
            }
        };
        let mut n = 0;
        let uri = loop {
            if let Some(u) = cloud.database_uri(&id).await? {
                break u;
            }
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(words::THE_DATABASE_TOOK_TOO_LONG.into()));
            }
            tokio::time::sleep(cloud.pace()).await;
        };
        lock(build).database_uri = Some(uri);
        end(StepKind::Database, since);
    }
    if c.files == Files::Spaces
        && let Some(since) = begin(StepKind::Bucket)
    {
        // a name of its own (Spaces' names are every account's), kept
        // before it is asked for: a retry after a call that made it and then
        // failed asks for the same one again, which Spaces answers as already
        // this account's, so a bucket is never made twice
        let (bucket, made, leftover) = {
            let mut b = lock(build);
            let name = b
                .made
                .bucket
                .get_or_insert_with(crate::spaces::bucket_name)
                .clone();
            (name, b.made.bucket_made, b.made.setup_key_id.clone())
        };
        // the key that makes it may make and delete every bucket in the
        // account: one a stopped build left is deleted first, and the step
        // goes no further until it is
        if let Some(old) = leftover {
            delete_setup_key(cloud, build, &old).await?;
        }
        if !made {
            // and any whose id was never kept (the app quit before it was,
            // or the answer that named it was lost)
            for old in cloud.setup_keys().await? {
                delete_setup_key(cloud, build, &old).await?;
            }
            let key = cloud.setup_key().await?;
            {
                let mut b = lock(build);
                b.made.setup_key_id = Some(key.0.clone());
                b.made.bucket_asked = true;
            }
            let r = cloud.create_bucket(&bucket, region, &key).await;
            // deleted whatever the bucket's answer
            let gone = delete_setup_key(cloud, build, &key.0).await;
            {
                let mut b = lock(build);
                match &r {
                    Ok(()) => b.made.bucket_made = true,
                    // another account's name: the next try picks another
                    Err(CloudError::NameTaken(_)) => {
                        b.made.bucket = None;
                        b.made.bucket_asked = false;
                    }
                    // refused: nothing was made
                    Err(
                        CloudError::Answered { .. }
                        | CloudError::Refused(_)
                        | CloudError::Forbidden(_),
                    ) => b.made.bucket_asked = false,
                    // no answer: it may be made, and stays counted
                    Err(_) => {}
                }
            }
            r?;
            gone?;
        }
        // the server's key, unless the server has it already: its secret
        // is never kept, so one made by a run that stopped is deleted and
        // another made
        let (needed, old) = {
            let b = lock(build);
            (
                b.bucket_key.is_none() && b.made.droplet.is_none(),
                b.made.bucket_key_id.clone(),
            )
        };
        if needed {
            if let Some(old) = old {
                // one already gone (deleted by hand, or by the call that
                // failed after deleting it) is as good as deleted
                match cloud.delete_key(&old).await {
                    Ok(()) | Err(CloudError::Answered { status: 404, .. }) => {}
                    Err(e) => return Err(e),
                }
                lock(build).made.bucket_key_id = None;
            }
            let key = cloud.bucket_key(&bucket).await?;
            let mut b = lock(build);
            b.made.bucket_key_id = Some(key.0.clone());
            b.bucket_key = Some(key);
        }
        end(StepKind::Bucket, since);
    }
    if let Some(since) = begin(StepKind::Address) {
        if lock(build).made.ip.is_none() {
            let ip = cloud.reserve_ip(region).await?;
            lock(build).made.ip = Some(ip);
        }
        end(StepKind::Address, since);
    }
    let ip = lock(build)
        .made
        .ip
        .clone()
        .ok_or_else(|| CloudError::Other(words::NO_ADDRESS_WAS_RESERVED.into()))?;
    // before the server is made, so that its first ask for a certificate finds
    // the name; else the user adds it while the rest goes on
    if let Some(domain) = c.domain()
        && let Some(since) = begin(StepKind::Dns)
    {
        // a help, never needed: whatever stops it leaves the record to the user
        let pointed = if c.own_dns {
            Pointed::NotOurs
        } else {
            cloud.point(domain, &ip).await.unwrap_or_else(|e| {
                log::warn!("the DNS record could not be added in the account: {e}");
                Pointed::NotOurs
            })
        };
        let mut there = pointed == Pointed::Here;
        {
            let mut b = lock(build);
            b.elsewhere = pointed == Pointed::Elsewhere;
            if let Pointed::Added(r) = pointed {
                b.made.record = Some(r);
                there = true;
            }
        }
        if there {
            end(StepKind::Dns, since);
        } else {
            lock(build).set(StepKind::Dns, StepState::NeedsYou { since });
        }
    }
    if let Some(since) = begin(StepKind::Server) {
        let had = lock(build).made.droplet;
        let droplet = match had {
            Some(d) => d,
            None => {
                let (uri, key, bucket) = {
                    let b = lock(build);
                    (
                        b.database_uri.clone(),
                        b.bucket_key.clone(),
                        b.made.bucket.clone().unwrap_or_default(),
                    )
                };
                let endpoint = crate::spaces::endpoint(region);
                let spaces = key.as_ref().map(|(k, s)| {
                    (
                        endpoint.as_str(),
                        region,
                        bucket.as_str(),
                        k.as_str(),
                        s.as_str(),
                    )
                });
                let secrets = Secrets {
                    image: &given.image,
                    pull: given
                        .pull
                        .as_ref()
                        .map(|(r, u, t)| (r.as_str(), u.as_str(), t.as_str())),
                    setup_secret: &given.setup_secret,
                    database_url: uri.as_deref(),
                    spaces,
                };
                let data = first_boot::user_data(c, &ip, &secrets)
                    .map_err(|e| CloudError::Other(Text::verbatim(e)))?;
                now(Part::Create);
                let d = cloud.create_droplet(name, region, &data).await?;
                lock(build).made.droplet = Some(d);
                d
            }
        };
        now(Part::Start);
        let mut n = 0;
        while !cloud.droplet_active(droplet).await? {
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(words::THE_SERVER_TOOK_TOO_LONG.into()));
            }
            tokio::time::sleep(cloud.pace()).await;
        }
        if !lock(build).made.assigned {
            now(Part::Attach);
            cloud.assign_ip(&ip, droplet).await?;
            lock(build).made.assigned = true;
        }
        if lock(build).made.firewall.is_none() {
            now(Part::Firewall);
            let f = cloud.create_firewall(name, droplet).await?;
            lock(build).made.firewall = Some(f);
        }
        end(StepKind::Server, since);
    }
    if let Some(since) = begin(StepKind::Install) {
        let mut n = 0;
        now(Part::StartUp);
        // its own page, not DigitalOcean's API: asked more often
        let pace = cloud.pace().min(Duration::from_secs(2));
        loop {
            match cloud.hear(&ip).await? {
                Heard::Up | Heard::Setup(Part::Name) => break,
                Heard::Setup(p) => {
                    stop_is_new = true;
                    now(p);
                }
                Heard::Stopped(p) if stop_is_new || since.elapsed() > TRIES_AGAIN_WITHIN => {
                    return Err(stopped(p));
                }
                Heard::Nothing | Heard::Stopped(_) => {}
            }
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(words::the_server_did_not_respond(
                    &format!("/var/log/{PDM_ID}-setup.log"),
                )));
            }
            tokio::time::sleep(pace).await;
        }
        end(StepKind::Install, since);
    }
    // the server waits for the name, and asks the domain's own name servers: this
    // computer's resolver would keep an early "no such name" for half an hour
    if let Some(domain) = c.domain()
        && !lock(build).done(StepKind::Certificate)
    {
        let began = Instant::now();
        if lock(build).done(StepKind::Dns) {
            let _ = begin(StepKind::Certificate);
        }
        let waited = cloud.hear(&ip).await? == Heard::Setup(Part::Name);
        loop {
            let there = if waited {
                match cloud.hear(&ip).await? {
                    Heard::Up => true,
                    Heard::Stopped(p) => return Err(stopped(p)),
                    _ => false,
                }
            } else {
                lock(build).done(StepKind::Dns) || cloud.resolves_to(domain, &ip).await?
            };
            if there {
                break;
            }
            // added in the account, and still not found: the domain's DNS is
            // really somewhere else
            if lock(build).done(StepKind::Dns) && began.elapsed() > FOUND_WITHIN {
                let mut b = lock(build);
                b.set(StepKind::Dns, StepState::NeedsYou { since: began });
                b.set(StepKind::Certificate, StepState::Waiting);
            }
            // the user's to do: no limit
            tokio::time::sleep(cloud.pace()).await;
        }
        if !lock(build).done(StepKind::Dns) {
            end(StepKind::Dns, began);
        }
    }
    let address = first_boot::address(c, &ip);
    if let Some(since) = begin(StepKind::Certificate) {
        let mut n = 0;
        while !cloud.answers_https(&address).await? {
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(
                    words::A_CERTIFICATE_COULD_NOT_BE_CREATED.into(),
                ));
            }
            tokio::time::sleep(cloud.pace()).await;
        }
        end(StepKind::Certificate, since);
    }
    lock(build).address = Some(address.clone());
    Ok(address)
}
