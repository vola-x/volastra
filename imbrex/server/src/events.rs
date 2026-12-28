//! Events (`pdm_protocol::events`): written with the change they tell
//! of ([`emit`]), in its transaction, and told to every connection that may
//! see them by the [`Hub`].
//!
//! Order: whoever writes an event holds one advisory lock from then to its
//! commit, so events commit in the order of their numbers and a connection
//! that has seen `n` has seen everything before `n`. Event-writing
//! transactions take turns at their end; for people clicking that costs
//! nothing.
//!
//! Delivery: each commit notifies `pdm_events`; the hub, listening,
//! reads what is new from the table (so a notification lost while its
//! connection came back costs nothing) and broadcasts it in-process. A
//! connection filters what its caller may see ([`Viewer`]) and, when it
//! falls behind the broadcast, reads the table again.

use crate::auth::Caller;
use crate::db::ms;
use crate::error::Result;
use pdm_protocol::{Event, Happened, OrgId, ProjectId, UserId, UserRef};
use sqlx::postgres::PgListener;
use sqlx::types::Json as Jsonb;
use sqlx::{PgConnection, PgPool};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

const CHANNEL: &str = "pdm_events";
/// Any number: the advisory lock event writers hold to their commit.
const EVENTS_LOCK: i64 = 0x7061_6e74_6576_6e74;
/// How many events a slow connection may fall behind before it reads the
/// table instead.
const BROADCAST: usize = 1024;

/// An event as stored: who may hear it, and what it says.
#[derive(Clone, Debug)]
pub struct Stored {
    pub org: Uuid,
    pub project: Option<Uuid>,
    pub only_user: Option<Uuid>,
    pub happened: Happened,
}

/// Writes `event` in `c`'s transaction, told when it commits. Call it last
/// before committing: from here to the commit, other writers wait.
pub async fn emit(
    c: &mut PgConnection,
    org: OrgId,
    project: Option<ProjectId>,
    only_user: Option<UserId>,
    by: Option<UserId>,
    event: &Event,
) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock($1)")
        .bind(EVENTS_LOCK)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "insert into events (org_id, project_id, only_user, by_user, event)
         values ($1, $2, $3, $4, $5)",
    )
    .bind(org.0)
    .bind(project.map(|p| p.0))
    .bind(only_user.map(|u| u.0))
    .bind(by.map(|u| u.0))
    .bind(Jsonb(event))
    .execute(&mut *c)
    .await?;
    sqlx::query("select pg_notify($1, '')")
        .bind(CHANNEL)
        .execute(&mut *c)
        .await?;
    Ok(())
}

impl Caller {
    /// [`emit`] as this caller, in `project`.
    pub async fn emit(
        &self,
        c: &mut PgConnection,
        project: Option<ProjectId>,
        event: Event,
    ) -> Result<()> {
        emit(c, self.org, project, None, Some(self.user), &event).await
    }

    /// [`emit`] as this caller, in `project`, told to `user` only.
    pub async fn emit_to(
        &self,
        c: &mut PgConnection,
        project: ProjectId,
        user: UserId,
        event: Event,
    ) -> Result<()> {
        emit(
            c,
            self.org,
            Some(project),
            Some(user),
            Some(self.user),
            &event,
        )
        .await
    }
}

/// The latest event's number (0 before the first).
pub async fn latest(pool: &PgPool) -> std::result::Result<u64, sqlx::Error> {
    let seq: i64 = sqlx::query_scalar("select coalesce(max(seq), 0) from events")
        .fetch_one(pool)
        .await?;
    Ok(seq as u64)
}

/// The oldest event kept (0: none yet): a connection back from before it
/// missed some, pruned.
pub async fn oldest(pool: &PgPool) -> std::result::Result<u64, sqlx::Error> {
    let seq: i64 = sqlx::query_scalar("select coalesce(min(seq), 0) from events")
        .fetch_one(pool)
        .await?;
    Ok(seq as u64)
}

/// Prunes events older than `keep`, now and every hour, keeping the latest
/// whatever its age, so the numbering never starts again from nothing. The
/// audit log stays the record (migration 0002).
pub fn prune_every_hour(pool: PgPool, keep: std::time::Duration) {
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            hourly.tick().await;
            let pruned = sqlx::query(
                "delete from events
                  where at < now() - make_interval(secs => $1)
                    and seq < (select max(seq) from events)",
            )
            .bind(keep.as_secs_f64())
            .execute(&pool)
            .await;
            match pruned {
                Ok(r) if r.rows_affected() > 0 => {
                    log::info!("pruned {} old events", r.rows_affected())
                }
                Ok(_) => {}
                Err(e) => log::warn!("old events could not be pruned: {e}"),
            }
        }
    });
}

/// The events after `after` (up to `upto`), of `org` or of every org, in
/// order.
pub async fn read(
    pool: &PgPool,
    org: Option<Uuid>,
    after: u64,
    upto: Option<u64>,
) -> std::result::Result<Vec<Stored>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        i64,
        Uuid,
        Option<Uuid>,
        Option<Uuid>,
        Jsonb<Event>,
        i64,
        Option<Uuid>,
        Option<String>,
    )> = sqlx::query_as(&format!(
        "select e.seq, e.org_id, e.project_id, e.only_user, e.event, {}, u.id, u.name
           from events e left join users u on u.id = e.by_user
          where e.seq > $1 and ($2::uuid is null or e.org_id = $2)
            and ($3::int8 is null or e.seq <= $3)
          order by e.seq",
        ms("e.at")
    ))
    .bind(after as i64)
    .bind(org)
    .bind(upto.map(|u| u as i64))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(seq, org, project, only_user, event, at, by, by_name)| Stored {
                org,
                project,
                only_user,
                happened: Happened {
                    seq: seq as u64,
                    at,
                    by: by.zip(by_name).map(|(id, name)| UserRef {
                        id: UserId(id),
                        name,
                    }),
                    project: project.map(ProjectId),
                    event: event.0,
                },
            },
        )
        .collect())
}

/// Tells this server's connections each event as it commits.
pub struct Hub {
    tx: broadcast::Sender<Arc<Stored>>,
}

impl Hub {
    /// Listens on `pool`'s database from now on.
    pub async fn start(pool: PgPool) -> std::result::Result<Arc<Hub>, sqlx::Error> {
        let (tx, _) = broadcast::channel(BROADCAST);
        let mut listener = PgListener::connect_with(&pool).await?;
        listener.listen(CHANNEL).await?;
        let mut last = latest(&pool).await?;
        let sender = tx.clone();
        tokio::spawn(async move {
            loop {
                // a notification, or the listener's connection lost and back:
                // either way, what is new is in the table
                if let Err(e) = listener.recv().await {
                    log::warn!("events: listening: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
                match read(&pool, None, last, None).await {
                    Ok(events) => {
                        for e in events {
                            last = e.happened.seq;
                            // nobody listening is fine
                            let _ = sender.send(Arc::new(e));
                        }
                    }
                    Err(e) => log::warn!("events: reading: {e}"),
                }
            }
        });
        Ok(Arc::new(Hub { tx }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Stored>> {
        self.tx.subscribe()
    }
}

/// What one connection's caller may hear: their org's events, in projects
/// they are in (all, for an org admin), and those told to them alone.
pub struct Viewer {
    org: Uuid,
    user: Uuid,
    admin: bool,
    projects: HashSet<Uuid>,
}

impl Viewer {
    pub async fn load(pool: &PgPool, caller: &Caller) -> std::result::Result<Viewer, sqlx::Error> {
        let projects: Vec<Uuid> =
            sqlx::query_scalar("select project_id from memberships where user_id = $1")
                .bind(caller.user.0)
                .fetch_all(pool)
                .await?;
        Ok(Viewer {
            org: caller.org.0,
            user: caller.user.0,
            admin: caller.admin,
            projects: projects.into_iter().collect(),
        })
    }

    /// Whether the caller hears `e`; being put in a project, they hear that
    /// and what happens in it from then on.
    pub fn hears(&mut self, e: &Stored) -> bool {
        if e.org != self.org || e.only_user.is_some_and(|u| u != self.user) {
            return false;
        }
        if let Event::MemberSet { project, member } = &e.happened.event
            && member.user.id.0 == self.user
        {
            self.projects.insert(project.0);
            return true;
        }
        if let Event::MemberRemoved { project, user } = &e.happened.event
            && user.id.0 == self.user
        {
            self.projects.remove(&project.0);
            return true;
        }
        // made an admin, or not one any more: hears every project, or only
        // its own, from now on
        if let Event::UserChanged { user, admin } = &e.happened.event
            && user.id.0 == self.user
        {
            self.admin = *admin;
        }
        match e.project {
            None => true,
            Some(p) => self.admin || self.projects.contains(&p),
        }
    }
}
