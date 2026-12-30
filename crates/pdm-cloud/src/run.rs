//! The plan run against a cloud. Each step does only what [`Made`] says is
//! not done, so a retry after a failure, after the window was closed, or
//! after the app was quit (the app keeps [`Made`] in Settings and gives it
//! back) goes on from where it stopped and never makes a second server.
//!
//! The run ends once the address answers over https; Create your account
//! and Sign in are the app's own calls, as Set Up on This Computer makes
//! them, and it marks them here.

use crate::choices::{Choices, Database, Files};
use crate::cloud::{Cloud, CloudError, Made};
use crate::first_boot::{self, Secrets};
use crate::plan::{Step, StepKind, plan};
use cad_brand::PDM_ID;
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
    Failed(String),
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
    pub fn failed(&self) -> Option<(&Step, &str)> {
        self.steps.iter().find_map(|(s, st)| match st {
            StepState::Failed(why) => Some((s, why.as_str())),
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

fn lock(b: &Arc<Mutex<Build>>) -> std::sync::MutexGuard<'_, Build> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

/// Deletes the key that made the bucket, trying three times; one already
/// gone is as good as deleted. Its id is forgotten once it is gone, and kept
/// while it is not, so Retry, or a build that carries on, deletes it.
async fn delete_setup_key(
    cloud: &dyn Cloud,
    build: &Arc<Mutex<Build>>,
    id: &str,
) -> Result<(), CloudError> {
    let mut last = None;
    for n in 0..3 {
        if n > 0 {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        match cloud.delete_key(id).await {
            Ok(()) | Err(CloudError::Answered { status: 404, .. }) => {
                lock(build).made.setup_key_id = None;
                return Ok(());
            }
            Err(e) => last = Some(e),
        }
    }
    log::warn!("the Spaces key {id} ({PDM_ID}-setup) was not deleted: {last:?}");
    Err(CloudError::Other(
        "The temporary key that made the Spaces bucket could not be deleted from your DigitalOcean account. Choose Retry to delete it.".into(),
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
        // the step that was running failed
        let running = b
            .steps
            .iter()
            .find(|(_, st)| matches!(st, StepState::Running { .. } | StepState::NeedsYou { .. }))
            .map(|(s, _)| s.kind);
        if let Some(k) = running {
            b.set(k, StepState::Failed(e.to_string()));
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
    let begin = |kind| {
        let mut b = lock(build);
        if b.done(kind) {
            return None;
        }
        let since = Instant::now();
        b.set(kind, StepState::Running { since });
        Some(since)
    };
    let end = |kind, since: Instant| {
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
                return Err(CloudError::Other("the database took too long".into()));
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
        .ok_or_else(|| CloudError::Other("no IP address was reserved".into()))?;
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
                let data = first_boot::user_data(c, &ip, &secrets).map_err(CloudError::Other)?;
                let d = cloud.create_droplet(name, region, &data).await?;
                lock(build).made.droplet = Some(d);
                d
            }
        };
        let mut n = 0;
        while !cloud.droplet_active(droplet).await? {
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(
                    "the server took too long to start".into(),
                ));
            }
            tokio::time::sleep(cloud.pace()).await;
        }
        if !lock(build).made.assigned {
            cloud.assign_ip(&ip, droplet).await?;
            lock(build).made.assigned = true;
        }
        if lock(build).made.firewall.is_none() {
            let f = cloud.create_firewall(name, droplet).await?;
            lock(build).made.firewall = Some(f);
        }
        end(StepKind::Server, since);
    }
    if let Some(since) = begin(StepKind::Install) {
        let mut n = 0;
        while !cloud.answers_http(&ip).await? {
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(format!(
                    "the server did not respond after it was set up. Its setup log is /var/log/{PDM_ID}-setup.log."
                )));
            }
            tokio::time::sleep(cloud.pace()).await;
        }
        end(StepKind::Install, since);
    }
    if let Some(domain) = c.domain()
        && let Some(since) = begin(StepKind::Dns)
    {
        // the user's to do: no limit
        lock(build).set(StepKind::Dns, StepState::NeedsYou { since });
        while !cloud.resolves_to(domain, &ip).await? {
            tokio::time::sleep(cloud.pace()).await;
        }
        end(StepKind::Dns, since);
    }
    let address = first_boot::address(c, &ip);
    if let Some(since) = begin(StepKind::Certificate) {
        let mut n = 0;
        while !cloud.answers_https(&address).await? {
            n += 1;
            if n > GIVE_UP {
                return Err(CloudError::Other(
                    "a certificate could not be created. Check that the DNS record points to the server.".into(),
                ));
            }
            tokio::time::sleep(cloud.pace()).await;
        }
        end(StepKind::Certificate, since);
    }
    lock(build).address = Some(address.clone());
    Ok(address)
}
