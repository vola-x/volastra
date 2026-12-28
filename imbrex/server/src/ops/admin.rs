//! Who may do what: the org's users, its projects and their members.

use crate::AppState;
use crate::auth::{self, Caller};
use crate::error::{Failure, Result};
use pdm_protocol::methods::{Done, NoParams, OnProject};
use pdm_protocol::{
    Computer, DeviceId, DeviceRef, ErrorCode, Event, Invite, Member, NewInvite, NewProject,
    NewUser, Org, OrgId, OrgMember, Project, ProjectId, ProjectRole, RemoveMember, Role,
    SetOrgMember, SetRole, StoreId, StoreLocation, User, UserId, UserRef,
};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

/// The org's users: anyone signed in sees who holds a lock or made a version.
pub async fn users(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<User>> {
    let rows: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
        "select id, email, name, admin from users
          where org_id = $1 and not disabled order by lower(name)",
    )
    .bind(caller.org.0)
    .fetch_all(&s.pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, email, name, admin)| User {
            id: UserId(id),
            email,
            name,
            admin,
        })
        .collect())
}

/// A new user in the caller's org (org admins).
pub async fn add_user(s: &AppState, caller: &Caller, req: NewUser) -> Result<User> {
    if !caller.admin {
        return Err(Failure::forbidden("Only an admin can add users"));
    }
    let email = auth::check_email(&req.email)?;
    let name = auth::check_name(&req.name, "the person")?;
    auth::check_password(&req.password)?;
    let hash = auth::hash_password(req.password).await?;
    let id = UserId::new();
    let mut tx = s.pool.begin().await?;
    sqlx::query(
        "insert into users (id, org_id, email, name, password_hash, admin)
         values ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id.0)
    .bind(caller.org.0)
    .bind(&email)
    .bind(&name)
    .bind(&hash)
    .bind(req.admin)
    .execute(&mut *tx)
    .await
    .map_err(|e| taken(e, "Another person already uses that email address"))?;
    caller
        .audit(
            &mut tx,
            "user.add",
            id.0,
            json!({"email": email, "admin": req.admin}),
        )
        .await?;
    caller
        .emit(
            &mut tx,
            None,
            Event::UserAdded {
                user: UserRef {
                    id,
                    name: name.clone(),
                },
            },
        )
        .await?;
    tx.commit().await?;
    Ok(User {
        id,
        email,
        name,
        admin: req.admin,
    })
}

/// How long an invitation's code is good for.
pub const INVITE_LIFE: std::time::Duration = std::time::Duration::from_secs(14 * 86_400);

/// An invitation into the caller's org (org admins):
/// the account made with no password, in the projects asked, and a
/// one-time code its person joins with. For someone invited who has not
/// joined, the same account and a new code, the old one void.
pub async fn invite(s: &AppState, caller: &Caller, req: NewInvite) -> Result<Invite> {
    if !caller.admin {
        return Err(Failure::forbidden("Only an admin can invite people"));
    }
    let email = auth::check_email(&req.email)?;
    let name = auth::check_name(&req.name, "the person")?;
    let mut tx = s.pool.begin().await?;
    let had: Option<(Uuid, String, bool, bool)> = sqlx::query_as(
        "select u.id, u.name, u.admin, i.user_id is not null from users u
           left join invites i on i.user_id = u.id
          where lower(u.email) = lower($1)",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    let user = match had {
        Some((_, _, _, false)) => {
            return Err(Failure::conflict(
                "Someone with that email address has already signed in",
            ));
        }
        Some((id, name, admin, true)) => User {
            id: UserId(id),
            email: email.clone(),
            name,
            admin,
        },
        None => {
            let id = UserId::new();
            sqlx::query(
                "insert into users (id, org_id, email, name, password_hash, admin)
                 values ($1, $2, $3, $4, '', $5)",
            )
            .bind(id.0)
            .bind(caller.org.0)
            .bind(&email)
            .bind(&name)
            .bind(req.admin)
            .execute(&mut *tx)
            .await
            .map_err(|e| taken(e, "Another person already uses that email address"))?;
            caller
                .emit(
                    &mut tx,
                    None,
                    Event::UserAdded {
                        user: UserRef {
                            id,
                            name: name.clone(),
                        },
                    },
                )
                .await?;
            User {
                id,
                email: email.clone(),
                name,
                admin: req.admin,
            }
        }
    };
    for p in &req.projects {
        let in_org: bool = sqlx::query_scalar(
            "select exists (select 1 from projects where id = $1 and org_id = $2)",
        )
        .bind(p.project.0)
        .bind(caller.org.0)
        .fetch_one(&mut *tx)
        .await?;
        if !in_org {
            return Err(Failure::not_found("That project does not exist"));
        }
        sqlx::query(
            "insert into memberships (project_id, user_id, role) values ($1, $2, $3)
             on conflict (project_id, user_id) do update set role = excluded.role",
        )
        .bind(p.project.0)
        .bind(user.id.0)
        .bind(p.role.as_str())
        .execute(&mut *tx)
        .await?;
        caller
            .emit(
                &mut tx,
                Some(p.project),
                Event::MemberSet {
                    project: p.project,
                    member: Member {
                        user: UserRef {
                            id: user.id,
                            name: user.name.clone(),
                        },
                        role: p.role,
                    },
                },
            )
            .await?;
    }
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| {
        log::error!("randomness: {e}");
        Failure::internal("The server could not create an invitation")
    })?;
    let code = crate::db::hex(&bytes);
    let expires_ms: i64 = sqlx::query_scalar(
        "insert into invites (user_id, code_sha256, made_by, expires_at)
         values ($1, $2, $3, now() + make_interval(secs => $4))
         on conflict (user_id) do update
            set code_sha256 = excluded.code_sha256, made_by = excluded.made_by,
                made_at = now(), expires_at = excluded.expires_at
         returning (extract(epoch from expires_at) * 1000)::bigint",
    )
    .bind(user.id.0)
    .bind(auth::token_sha256(&code).as_slice())
    .bind(caller.user.0)
    .bind(INVITE_LIFE.as_secs() as f64)
    .fetch_one(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "user.invite",
            user.id.0,
            json!({"email": email, "admin": user.admin, "projects": req.projects.len()}),
        )
        .await?;
    tx.commit().await?;
    let link = s
        .opts
        .base_url()
        .map(|b| format!("{b}/join#{code}"))
        .unwrap_or_default();
    Ok(Invite {
        user,
        code,
        link,
        expires_ms,
    })
}

/// The projects the caller is in (an org admin: all of the org's).
pub async fn projects(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<Project>> {
    let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "select p.id, p.name, m.role from projects p
           left join memberships m on m.project_id = p.id and m.user_id = $2
          where p.org_id = $1 and ($3 or m.role is not null)
          order by lower(p.name)",
    )
    .bind(caller.org.0)
    .bind(caller.user.0)
    .bind(caller.admin)
    .fetch_all(&s.pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, role)| Project {
            id: ProjectId(id),
            name,
            role: if caller.admin {
                Role::Admin
            } else {
                role.as_deref()
                    .and_then(Role::parse)
                    .unwrap_or(Role::Viewer)
            },
        })
        .collect())
}

/// For each project the caller is an admin of (an org admin, every one),
/// the other projects whose items the newest version on any of its items'
/// branches uses: the app warns when someone is given the
/// project without them. A project using none is left out.
pub async fn project_uses(
    s: &AppState,
    caller: &Caller,
    _: NoParams,
) -> Result<Vec<pdm_protocol::ProjectUses>> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "select distinct i.project_id, t.project_id, tp.name
           from branches b
           join versions v on v.id = b.head_id
           join items i on i.id = v.item_id
           join projects p on p.id = i.project_id
           join version_refs r on r.version_id = v.id
           join items t on t.id = r.to_item
           join projects tp on tp.id = t.project_id
           left join memberships m on m.project_id = p.id and m.user_id = $2
          where p.org_id = $1 and b.deleted_at is null
            and t.project_id <> i.project_id
            and ($3 or m.role = 'admin')
          order by i.project_id, tp.name",
    )
    .bind(caller.org.0)
    .bind(caller.user.0)
    .bind(caller.admin)
    .fetch_all(&s.pool)
    .await?;
    let mut out: Vec<pdm_protocol::ProjectUses> = vec![];
    for (project, used, name) in rows {
        let project = ProjectId(project);
        let at = match out.iter().position(|u| u.project == project) {
            Some(i) => i,
            None => {
                out.push(pdm_protocol::ProjectUses {
                    project,
                    uses: vec![],
                });
                out.len() - 1
            }
        };
        out[at].uses.push(pdm_protocol::ProjectRef {
            id: ProjectId(used),
            name,
        });
    }
    Ok(out)
}

/// A new project (org admins).
pub async fn add_project(s: &AppState, caller: &Caller, req: NewProject) -> Result<Project> {
    if !caller.admin {
        return Err(Failure::forbidden("Only an admin can create projects"));
    }
    let name = auth::check_name(&req.name, "the project")?;
    let id = ProjectId::new();
    let mut tx = s.pool.begin().await?;
    sqlx::query("insert into projects (id, org_id, name) values ($1, $2, $3)")
        .bind(id.0)
        .bind(caller.org.0)
        .bind(&name)
        .execute(&mut *tx)
        .await
        .map_err(|e| taken(e, "There is already a project with that name"))?;
    caller
        .audit(&mut tx, "project.add", id.0, json!({"name": name}))
        .await?;
    caller
        .emit(
            &mut tx,
            Some(id),
            Event::ProjectAdded {
                project: id,
                name: name.clone(),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(Project {
        id,
        name,
        role: Role::Admin,
    })
}

pub async fn members(s: &AppState, caller: &Caller, p: OnProject) -> Result<Vec<Member>> {
    let mut c = s.pool.acquire().await?;
    auth::role(&mut c, caller, p.project).await?;
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "select u.id, u.name, m.role from memberships m join users u on u.id = m.user_id
          where m.project_id = $1 order by lower(u.name)",
    )
    .bind(p.project.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, name, role)| {
            Some(Member {
                user: UserRef {
                    id: UserId(id),
                    name,
                },
                role: Role::parse(&role)?,
            })
        })
        .collect())
}

/// Gives a user of the org a role in the project (its admins).
pub async fn set_role(s: &AppState, caller: &Caller, req: SetRole) -> Result<Member> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, req.project).await?;
    auth::need(role, Role::Admin, "change who is in this project")?;
    let name: Option<String> =
        sqlx::query_scalar("select name from users where id = $1 and org_id = $2")
            .bind(req.user.0)
            .bind(caller.org.0)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(name) = name else {
        return Err(Failure::not_found("That person does not exist"));
    };
    sqlx::query(
        "insert into memberships (project_id, user_id, role) values ($1, $2, $3)
         on conflict (project_id, user_id) do update set role = excluded.role",
    )
    .bind(req.project.0)
    .bind(req.user.0)
    .bind(req.role.as_str())
    .execute(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "project.member",
            req.project.0,
            json!({"user": req.user, "role": req.role}),
        )
        .await?;
    let member = Member {
        user: UserRef { id: req.user, name },
        role: req.role,
    };
    caller
        .emit(
            &mut tx,
            Some(req.project),
            Event::MemberSet {
                project: req.project,
                member: member.clone(),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(member)
}

/// Takes a user out of a project (its admins); they no longer hear it.
pub async fn remove_member(s: &AppState, caller: &Caller, req: RemoveMember) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, req.project).await?;
    auth::need(role, Role::Admin, "change who is in this project")?;
    let name = user_name(&mut tx, caller, req.user).await?;
    remove(&mut tx, caller, req.project, UserRef { id: req.user, name }).await?;
    tx.commit().await?;
    Ok(Done {})
}

async fn user_name(c: &mut PgConnection, caller: &Caller, user: UserId) -> Result<String> {
    let name: Option<String> =
        sqlx::query_scalar("select name from users where id = $1 and org_id = $2")
            .bind(user.0)
            .bind(caller.org.0)
            .fetch_optional(&mut *c)
            .await?;
    name.ok_or_else(|| Failure::not_found("That person does not exist"))
}

async fn remove(
    c: &mut PgConnection,
    caller: &Caller,
    project: ProjectId,
    user: UserRef,
) -> Result<()> {
    // a lock is never broken: someone holding one in
    // the project lets it go first, or it would stay locked for good
    let held: Vec<String> = sqlx::query_scalar(
        "select coalesce(v.title, b.name) from locks l
           join branches b on b.id = l.branch_id
           join items i on i.id = b.item_id
           left join versions v on v.id = b.head_id
          where l.user_id = $1 and i.project_id = $2
          order by 1",
    )
    .bind(user.id.0)
    .bind(project.0)
    .fetch_all(&mut *c)
    .await?;
    if !held.is_empty() {
        return Err(Failure::conflict(format!(
            "{} has {} locked in this project. They must unlock it first, and commit any changes they want to keep.",
            user.name,
            held.join(", ")
        )));
    }
    sqlx::query("delete from memberships where project_id = $1 and user_id = $2")
        .bind(project.0)
        .bind(user.id.0)
        .execute(&mut *c)
        .await?;
    caller
        .audit(
            &mut *c,
            "project.member_removed",
            project.0,
            json!({"user": user.id}),
        )
        .await?;
    caller
        .emit(
            &mut *c,
            Some(project),
            Event::MemberRemoved { project, user },
        )
        .await?;
    Ok(())
}

async fn put(
    c: &mut PgConnection,
    caller: &Caller,
    project: ProjectId,
    user: UserRef,
    role: Role,
) -> Result<()> {
    sqlx::query(
        "insert into memberships (project_id, user_id, role) values ($1, $2, $3)
         on conflict (project_id, user_id) do update set role = excluded.role",
    )
    .bind(project.0)
    .bind(user.id.0)
    .bind(role.as_str())
    .execute(&mut *c)
    .await?;
    caller
        .audit(
            &mut *c,
            "project.member",
            project.0,
            json!({"user": user.id, "role": role}),
        )
        .await?;
    caller
        .emit(
            &mut *c,
            Some(project),
            Event::MemberSet {
                project,
                member: Member { user, role },
            },
        )
        .await?;
    Ok(())
}

/// Every member of the org with their projects' roles and when they were
/// last heard from (org admins).
pub async fn org_members(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<OrgMember>> {
    if !caller.admin {
        return Err(Failure::forbidden(
            "Only an admin can see the organisation's members",
        ));
    }
    let mut c = s.pool.acquire().await?;
    load_org_members(&mut c, caller, None).await
}

async fn load_org_members(
    c: &mut PgConnection,
    caller: &Caller,
    only: Option<UserId>,
) -> Result<Vec<OrgMember>> {
    let rows: Vec<(Uuid, String, String, bool, Option<f64>)> = sqlx::query_as(
        "select u.id, u.email, u.name, u.admin,
                -- signed-out devices too: none only for someone who never
                -- signed in (invited)
                (select extract(epoch from max(d.last_seen_at)) * 1000 from devices d
                  where d.user_id = u.id)::float8
           from users u
          where u.org_id = $1 and not u.disabled and ($2::uuid is null or u.id = $2)
          order by lower(u.name)",
    )
    .bind(caller.org.0)
    .bind(only.map(|u| u.0))
    .fetch_all(&mut *c)
    .await?;
    let roles: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "select m.user_id, m.project_id, m.role from memberships m
           join projects p on p.id = m.project_id
          where p.org_id = $1 order by lower(p.name)",
    )
    .bind(caller.org.0)
    .fetch_all(&mut *c)
    .await?;
    let mut by: BTreeMap<Uuid, Vec<ProjectRole>> = BTreeMap::new();
    for (user, project, role) in roles {
        if let Some(role) = Role::parse(&role) {
            by.entry(user).or_default().push(ProjectRole {
                project: ProjectId(project),
                role,
            });
        }
    }
    // each signed-in computer and what it runs, newest heard first
    type Run = (
        Uuid,
        Uuid,
        String,
        Option<String>,
        Option<f64>,
        Vec<i32>,
        f64,
        Option<String>,
    );
    let runs: Vec<Run> = sqlx::query_as(
        "select d.user_id, d.id, d.name, d.app_version,
                (extract(epoch from d.app_built_at) * 1000)::float8, d.speaks,
                (extract(epoch from d.last_seen_at) * 1000)::float8, d.link_version
           from devices d join users u on u.id = d.user_id
          where u.org_id = $1 and d.revoked_at is null and ($2::uuid is null or u.id = $2)
          order by d.last_seen_at desc",
    )
    .bind(caller.org.0)
    .bind(only.map(|u| u.0))
    .fetch_all(&mut *c)
    .await?;
    let mut computers: BTreeMap<Uuid, Vec<Computer>> = BTreeMap::new();
    for (user, device, name, version, built, speaks, seen, link) in runs {
        computers.entry(user).or_default().push(Computer {
            device: DeviceRef {
                id: DeviceId(device),
                name,
            },
            app_version: version,
            app_built_ms: built.map(|b| b as i64),
            link_version: link,
            speaks: speaks
                .into_iter()
                .filter_map(|n| u32::try_from(n).ok())
                .collect(),
            last_seen: seen as i64,
        });
    }
    Ok(rows
        .into_iter()
        .map(|(id, email, name, admin, seen)| OrgMember {
            computers: computers.remove(&id).unwrap_or_default(),
            projects: by.remove(&id).unwrap_or_default(),
            user: User {
                id: UserId(id),
                email,
                name,
                admin,
            },
            last_seen: seen.map(|ms| ms as i64),
        })
        .collect())
}

/// Sets a member's role across their projects, the projects they are in,
/// or both (org admins). Admin makes them an org admin; an org admin
/// never takes that from the last one.
pub async fn set_org_member(s: &AppState, caller: &Caller, req: SetOrgMember) -> Result<OrgMember> {
    if !caller.admin {
        return Err(Failure::forbidden(
            "Only an admin can change who is in a project",
        ));
    }
    let mut tx = s.pool.begin().await?;
    let name = user_name(&mut tx, caller, req.user).await?;
    let user = UserRef { id: req.user, name };
    let now: Vec<(Uuid, String)> =
        sqlx::query_as("select project_id, role from memberships where user_id = $1")
            .bind(req.user.0)
            .fetch_all(&mut *tx)
            .await?;
    let now: BTreeMap<ProjectId, Role> = now
        .into_iter()
        .filter_map(|(p, r)| Some((ProjectId(p), Role::parse(&r)?)))
        .collect();
    // the role they have most, for projects they join
    let usual = {
        let mut count: BTreeMap<Role, usize> = BTreeMap::new();
        for r in now.values() {
            *count.entry(*r).or_default() += 1;
        }
        count
            .into_iter()
            .max_by_key(|(r, n)| (*n, *r))
            .map(|(r, _)| r)
            .unwrap_or(Role::Editor)
    };
    if let Some(role) = req.role {
        let admin = role == Role::Admin;
        let was: bool = sqlx::query_scalar("select admin from users where id = $1")
            .bind(req.user.0)
            .fetch_one(&mut *tx)
            .await?;
        if was && !admin {
            let admins: i64 = sqlx::query_scalar(
                "select count(*) from users where org_id = $1 and admin and not disabled",
            )
            .bind(caller.org.0)
            .fetch_one(&mut *tx)
            .await?;
            if admins <= 1 {
                return Err(Failure::conflict(
                    "The organisation needs at least one admin. Make someone else an admin first.",
                ));
            }
        }
        if was != admin {
            sqlx::query("update users set admin = $2 where id = $1")
                .bind(req.user.0)
                .bind(admin)
                .execute(&mut *tx)
                .await?;
            caller
                .audit(&mut tx, "user.admin", req.user.0, json!({"admin": admin}))
                .await?;
            caller
                .emit(
                    &mut tx,
                    None,
                    Event::UserChanged {
                        user: user.clone(),
                        admin,
                    },
                )
                .await?;
        }
    }
    let role = req.role.unwrap_or(usual);
    let want: Vec<ProjectId> = match &req.projects {
        Some(p) => {
            let mut v = p.clone();
            v.sort_by_key(|p| p.0);
            v.dedup();
            v
        }
        None => now.keys().copied().collect(),
    };
    for p in &want {
        let known: bool = sqlx::query_scalar(
            "select exists (select 1 from projects where id = $1 and org_id = $2)",
        )
        .bind(p.0)
        .bind(caller.org.0)
        .fetch_one(&mut *tx)
        .await?;
        if !known {
            return Err(Failure::not_found("That project does not exist"));
        }
        if now.get(p) != Some(&role) {
            put(&mut tx, caller, *p, user.clone(), role).await?;
        }
    }
    for p in now.keys().filter(|p| !want.contains(p)) {
        remove(&mut tx, caller, *p, user.clone()).await?;
    }
    let out = load_org_members(&mut tx, caller, Some(req.user))
        .await?
        .pop()
        .ok_or_else(|| Failure::not_found("That person does not exist"))?;
    tx.commit().await?;
    Ok(out)
}

/// A unique key refused, said as `what`.
fn taken(e: sqlx::Error, what: &str) -> Failure {
    match Failure::from(e) {
        f if f.code == ErrorCode::Conflict => Failure::conflict(what),
        f => f,
    }
}

/// Says where the org's store is (org admins): what `hello` tells a
/// computer before it signs in, and Settings fills the store with.
pub async fn set_store_location(s: &AppState, caller: &Caller, req: StoreLocation) -> Result<Org> {
    if !caller.admin {
        return Err(Failure::forbidden(
            "Only an admin can change the store's location",
        ));
    }
    let location = req.location.trim().to_owned();
    if location.len() > 1000 {
        return Err(Failure::new(
            ErrorCode::Invalid,
            "The store's location is too long",
        ));
    }
    let mut tx = s.pool.begin().await?;
    let (id, name, store): (Uuid, String, Uuid) = sqlx::query_as(
        "update orgs set store_location = $2 where id = $1 returning id, name, store_id",
    )
    .bind(caller.org.0)
    .bind(&location)
    .fetch_one(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "org.set_store_location",
            id,
            json!({ "location": location }),
        )
        .await?;
    tx.commit().await?;
    Ok(Org {
        id: OrgId(id),
        name,
        store: StoreId(store),
        store_location: location,
        served: crate::served(),
    })
}
