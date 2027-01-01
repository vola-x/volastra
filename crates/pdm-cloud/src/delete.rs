//! Deleting what a set-up made in the cloud, and nothing else: only what
//! [`Made`] names is ever asked for, by its id. Each thing leaves `Made` once
//! it is gone, so a deletion that stops goes on from there.

use crate::cloud::{Cloud, CloudError, Made};
use crate::run::{StepState, drop_key};
use cad_words::Text;
use cad_words::pdm_cloud::delete as words;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A thing a set-up made, in the order they are deleted: what points at the
/// server before it, and what it uses after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Record,
    Firewall,
    Server,
    Database,
    Files,
    /// The reserved address, last: DigitalOcean may hold on to it for some
    /// minutes after its server is deleted, and bills it until then.
    Address,
}

impl Thing {
    /// The step that deletes it.
    pub fn title(self) -> Text {
        match self {
            Thing::Record => words::DELETE_THE_DNS_RECORD.into(),
            Thing::Firewall => words::DELETE_THE_FIREWALL.into(),
            Thing::Server => words::DELETE_THE_SERVER.into(),
            Thing::Database => words::DELETE_THE_MANAGED_DATABASE.into(),
            Thing::Files => words::DELETE_THE_SPACES_BUCKET.into(),
            Thing::Address => words::RELEASE_THE_SERVERS_ADDRESS.into(),
        }
    }
}

/// What of `made` is, or may be, in the account.
pub fn things(made: &Made) -> Vec<Thing> {
    let files = made.bucket_asked
        || made.bucket_made
        || made.setup_key_id.is_some()
        || made.bucket_key_id.is_some();
    [
        (Thing::Record, made.record.is_some()),
        (Thing::Firewall, made.firewall.is_some()),
        (Thing::Server, made.droplet.is_some()),
        (Thing::Database, made.database.is_some()),
        (Thing::Files, files),
        (Thing::Address, made.ip.is_some()),
    ]
    .into_iter()
    .filter_map(|(t, there)| there.then_some(t))
    .collect()
}

/// A deletion as it stands, shared with the app, which draws it.
#[derive(Clone, Debug)]
pub struct Deletion {
    pub steps: Vec<(Thing, StepState)>,
    /// What is left.
    pub made: Made,
    pub running: bool,
}

impl Deletion {
    pub fn new(made: Made) -> Deletion {
        Deletion {
            steps: things(&made)
                .into_iter()
                .map(|t| (t, StepState::Waiting))
                .collect(),
            made,
            running: false,
        }
    }

    pub fn failed(&self) -> bool {
        self.steps
            .iter()
            .any(|(_, st)| matches!(st, StepState::Failed(_)))
    }

    /// Whether everything is gone.
    pub fn finished(&self) -> bool {
        self.steps
            .iter()
            .all(|(_, st)| matches!(st, StepState::Done { .. }))
    }

    /// What failed, to do again.
    pub fn again(&mut self) {
        for (_, st) in &mut self.steps {
            if matches!(st, StepState::Failed(_)) {
                *st = StepState::Waiting;
            }
        }
    }

    fn set(&mut self, thing: Thing, state: StepState) {
        if let Some((_, st)) = self.steps.iter_mut().find(|(t, _)| *t == thing) {
            *st = state;
        }
    }
}

/// The longest the server and the address are waited for, in the cloud's
/// paces: half an hour.
const GIVE_UP: u32 = 360;
/// The most rounds of a bucket's files deleted: a thousand each.
const ROUNDS: u32 = 10_000;

fn lock(d: &Arc<Mutex<Deletion>>) -> std::sync::MutexGuard<'_, Deletion> {
    d.lock().unwrap_or_else(|e| e.into_inner())
}

/// A thing that is not there is as good as deleted.
fn gone(r: Result<(), CloudError>) -> Result<(), CloudError> {
    match r {
        Err(CloudError::Answered { status: 404, .. }) => Ok(()),
        r => r,
    }
}

/// Deletes what is left, in `region`. What fails does not hold up the rest,
/// which is billed until it is gone, unless the token is refused or
/// DigitalOcean does not answer.
pub async fn run(cloud: &dyn Cloud, region: &str, d: Arc<Mutex<Deletion>>) {
    lock(&d).running = true;
    all(cloud, region, &d).await;
    lock(&d).running = false;
}

async fn all(cloud: &dyn Cloud, region: &str, d: &Arc<Mutex<Deletion>>) {
    let (steps, begun, made) = {
        let g = lock(d);
        let begun = g
            .steps
            .iter()
            .any(|(_, st)| matches!(st, StepState::Done { .. }));
        (
            g.steps
                .iter()
                .filter(|(_, st)| !matches!(st, StepState::Done { .. }))
                .map(|(t, _)| *t)
                .collect::<Vec<_>>(),
            begun,
            g.made.clone(),
        )
    };
    let Some(first) = steps.first().copied() else {
        return;
    };
    // another account's token finds nothing, and would count it all as gone
    if !begun {
        lock(d).set(
            first,
            StepState::Running {
                since: Instant::now(),
            },
        );
        let why = match cloud.finds(&made).await {
            Ok(true) => None,
            Ok(false) => Some(words::NONE_OF_IT_IS_IN_THE_ACCOUNT.into()),
            Err(e) => Some(e.text()),
        };
        if let Some(why) = why {
            lock(d).set(first, StepState::Failed(why));
            return;
        }
    }
    for thing in steps {
        let since = Instant::now();
        lock(d).set(thing, StepState::Running { since });
        let r = match thing {
            Thing::Record => record(cloud, d).await,
            Thing::Firewall => firewall(cloud, d).await,
            Thing::Server => server(cloud, d).await,
            Thing::Database => database(cloud, d).await,
            Thing::Files => files(cloud, region, d).await,
            Thing::Address => address(cloud, d).await,
        };
        match r {
            Ok(()) => lock(d).set(
                thing,
                StepState::Done {
                    took: since.elapsed(),
                },
            ),
            Err(e) => {
                log::warn!("deleting {thing:?}: {e}");
                lock(d).set(thing, StepState::Failed(e.text()));
                if matches!(e, CloudError::Refused(_) | CloudError::Unreachable(_)) {
                    return;
                }
            }
        }
    }
}

async fn record(cloud: &dyn Cloud, d: &Arc<Mutex<Deletion>>) -> Result<(), CloudError> {
    let (had, ip) = {
        let g = lock(d);
        (g.made.record.clone(), g.made.ip.clone())
    };
    if let (Some(r), Some(ip)) = (had, ip) {
        gone(cloud.delete_record(&r, &ip).await)?;
    }
    lock(d).made.record = None;
    Ok(())
}

async fn firewall(cloud: &dyn Cloud, d: &Arc<Mutex<Deletion>>) -> Result<(), CloudError> {
    let had = lock(d).made.firewall.clone();
    if let Some(id) = had {
        gone(cloud.delete_firewall(&id).await)?;
    }
    lock(d).made.firewall = None;
    Ok(())
}

async fn server(cloud: &dyn Cloud, d: &Arc<Mutex<Deletion>>) -> Result<(), CloudError> {
    let (had, ip) = {
        let g = lock(d);
        (g.made.droplet, g.made.ip.clone())
    };
    let Some(id) = had else {
        return Ok(());
    };
    // detached first, so that it can be released without waiting for the
    // server to be gone. A help alone: one still attached is let go with it
    if let Some(ip) = ip
        && let Err(e) = cloud.detach_ip(&ip).await
    {
        log::info!("the address was not detached first: {e}");
    }
    gone(cloud.delete_droplet(id).await)?;
    let mut n = 0;
    while !cloud.droplet_gone(id).await? {
        n += 1;
        if n > GIVE_UP {
            return Err(CloudError::Other(
                words::THE_SERVER_IS_STILL_BEING_DELETED.into(),
            ));
        }
        tokio::time::sleep(cloud.pace()).await;
    }
    let mut g = lock(d);
    g.made.droplet = None;
    g.made.assigned = false;
    Ok(())
}

async fn database(cloud: &dyn Cloud, d: &Arc<Mutex<Deletion>>) -> Result<(), CloudError> {
    let had = lock(d).made.database.clone();
    if let Some(id) = had {
        gone(cloud.delete_database(&id).await)?;
    }
    lock(d).made.database = None;
    Ok(())
}

/// The server's key, then the bucket, emptied with a key made for it, which
/// may delete every bucket in the account and is deleted whatever happens.
async fn files(
    cloud: &dyn Cloud,
    region: &str,
    d: &Arc<Mutex<Deletion>>,
) -> Result<(), CloudError> {
    let made = lock(d).made.clone();
    if let Some(old) = made.setup_key_id {
        drop_key(cloud, &old).await?;
        lock(d).made.setup_key_id = None;
    }
    if let Some(key) = made.bucket_key_id {
        drop_key(cloud, &key).await?;
        lock(d).made.bucket_key_id = None;
    }
    if let Some(bucket) = made
        .bucket
        .filter(|_| made.bucket_asked || made.bucket_made)
    {
        let key = cloud.setup_key().await?;
        lock(d).made.setup_key_id = Some(key.0.clone());
        let emptied = empty(cloud, &bucket, region, &key).await;
        let dropped = drop_key(cloud, &key.0).await;
        if dropped.is_ok() {
            lock(d).made.setup_key_id = None;
        }
        emptied?;
        let mut g = lock(d);
        g.made.bucket = None;
        g.made.bucket_asked = false;
        g.made.bucket_made = false;
        drop(g);
        dropped?;
    }
    Ok(())
}

async fn empty(
    cloud: &dyn Cloud,
    bucket: &str,
    region: &str,
    key: &(String, String),
) -> Result<(), CloudError> {
    for _ in 0..ROUNDS {
        if cloud.empty_bucket(bucket, region, key).await? == 0
            && cloud.delete_bucket(bucket, region, key).await?
        {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(CloudError::Other(words::THE_BUCKET_STILL_HAS_FILES.into()))
}

async fn address(cloud: &dyn Cloud, d: &Arc<Mutex<Deletion>>) -> Result<(), CloudError> {
    let (had, server) = {
        let g = lock(d);
        (g.made.ip.clone(), g.made.droplet.is_some())
    };
    let Some(ip) = had else {
        return Ok(());
    };
    // its server could not be deleted, and still uses it: both are retried
    if server {
        return Err(CloudError::Other(
            words::THE_ADDRESS_WAITS_FOR_THE_SERVER.into(),
        ));
    }
    for _ in 0..GIVE_UP {
        match cloud.release_ip(&ip).await {
            Ok(true) => {
                lock(d).made.ip = None;
                return Ok(());
            }
            // a network that drops out for a moment is not worth giving up on
            Ok(false) | Err(CloudError::Unreachable(_)) => {}
            Err(e) => return Err(e),
        }
        tokio::time::sleep(cloud.pace()).await;
    }
    Err(CloudError::Other(
        words::THE_ADDRESS_WAS_NOT_RELEASED.into(),
    ))
}
