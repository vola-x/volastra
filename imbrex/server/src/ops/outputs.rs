//! A release's outputs: made when the release is
//! final, one per item and kind, by the computer that submitted it (any
//! computer may make one still missing); each moves only forward and its
//! file is attached once. The server never reads the file: the maker
//! writes it into the store beside the version and says its hash.

use crate::AppState;
use crate::auth::{self, Caller};
use crate::db::ms;
use crate::error::{Failure, Result};
use pdm_protocol::{
    DeviceId, Event, FileRef, ItemKind, Level, Output, OutputConfiguration, OutputFile, OutputId,
    OutputKind, OutputQuery, OutputSet, OutputState, ProjectId, ReleaseId, Role, SetOutput, UserId,
    UserRef,
};
use sqlx::PgConnection;
use uuid::Uuid;

/// How long a computer may say it is making an output before another may
/// take it over (it may have gone away).
const STALE_MINUTES: i64 = 30;

/// The configurations a version's manifest lists, as `(id, name)`; empty:
/// it has one.
pub(crate) async fn configurations_of(
    c: &mut PgConnection,
    version: Uuid,
) -> Result<Vec<(i64, String)>> {
    let listed: Option<serde_json::Value> =
        sqlx::query_scalar("select manifest -> 'configurations' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?
            .flatten();
    Ok(listed
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|x| Some((x.get("id")?.as_i64()?, x.get("name")?.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default())
}

/// The lines a release revises, each with its kind and its version's
/// configurations where it has more than one.
async fn lines_of(
    c: &mut PgConnection,
    release: ReleaseId,
) -> Result<Vec<(Uuid, Uuid, ItemKind, Vec<(i64, String)>)>> {
    let lines: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "select l.item_id, l.version_id, i.kind from release_lines l
           join items i on i.id = l.item_id
          where l.release_id = $1 and not l.stays",
    )
    .bind(release.0)
    .fetch_all(&mut *c)
    .await?;
    let mut out = Vec::with_capacity(lines.len());
    for (item, version, kind) in lines {
        let kind = ItemKind::parse(&kind)
            .ok_or_else(|| Failure::internal("The server could not read a saved item type"))?;
        let mut configurations = configurations_of(c, version).await?;
        if configurations.len() < 2 {
            configurations.clear();
        }
        out.push((item, version, kind, configurations));
    }
    Ok(out)
}

/// The sets of algorithmic parts' arguments a version's manifest says it
/// uses, each with the item and version it is of; one
/// set once, whatever uses it.
pub(crate) async fn sets_of(
    c: &mut PgConnection,
    version: Uuid,
) -> Result<Vec<(Uuid, Uuid, OutputSet)>> {
    let listed: Option<serde_json::Value> =
        sqlx::query_scalar("select manifest -> 'references' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?
            .flatten();
    let mut out: Vec<(Uuid, Uuid, OutputSet)> = vec![];
    let references: Vec<pdm_protocol::Reference> = listed
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    for r in references {
        for u in r.sets {
            if out
                .iter()
                .any(|(_, v, s)| *v == r.version.0 && s.key == u.key)
            {
                continue;
            }
            out.push((
                r.item.0,
                r.version.0,
                OutputSet {
                    key: u.key,
                    values: u.values,
                    label: u.label,
                    part_number: u.part_number,
                },
            ));
        }
    }
    Ok(out)
}

/// One output, none where the release has it already; whether it was new.
async fn insert(
    c: &mut PgConnection,
    release: ReleaseId,
    item: Uuid,
    version: Uuid,
    kind: OutputKind,
    configuration: Option<&(i64, String)>,
    set: Option<&OutputSet>,
) -> Result<bool> {
    let done = sqlx::query(
        "insert into outputs (id, release_id, item_id, version_id, kind,
                              configuration, configuration_name, algo_set)
         values ($1, $2, $3, $4, $5, $6, $7, $8) on conflict do nothing",
    )
    .bind(OutputId::new().0)
    .bind(release.0)
    .bind(item)
    .bind(version)
    .bind(kind.as_str())
    .bind(configuration.map(|c| c.0))
    .bind(configuration.map(|c| c.1.clone()))
    .bind(set.map(|s| sqlx::types::Json(s.clone())))
    .execute(&mut *c)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A release about to be made that holds parts with configurations: a `geometry` output for each configuration of each,
/// to bake before the release is. How many there are; none: nothing to
/// bake, and the release is made at once.
pub(crate) async fn create_geometry(c: &mut PgConnection, release: ReleaseId) -> Result<u32> {
    let mut n = 0;
    for (item, version, kind, configurations) in lines_of(c, release).await? {
        // an assembly builds nothing: its parts' are baked with them
        if kind != ItemKind::Part {
            continue;
        }
        for configuration in &configurations {
            insert(
                c,
                release,
                item,
                version,
                OutputKind::Geometry,
                Some(configuration),
                None,
            )
            .await?;
            n += 1;
        }
    }
    // each set of an algorithmic part's arguments an assembly uses: baked into a file beside the part's version, read
    // in place of running its script; the part itself bakes nothing
    for (_, version, kind, _) in lines_of(c, release).await? {
        if kind != ItemKind::Assembly {
            continue;
        }
        for (item, of, set) in sets_of(c, version).await? {
            if insert(c, release, item, of, OutputKind::Geometry, None, Some(&set)).await? {
                n += 1;
            }
        }
    }
    Ok(n)
}

/// A final release's outputs: one per item it revises and each kind that
/// item makes, and for a part or an assembly with configurations one of
/// each kind per configuration. Lines that stay keep the outputs their
/// release made.
pub(crate) async fn create(c: &mut PgConnection, release: ReleaseId) -> Result<()> {
    for (item, version, kind, configurations) in lines_of(c, release).await? {
        for k in OutputKind::of(kind) {
            if configurations.is_empty() || kind == ItemKind::Drawing {
                insert(c, release, item, version, *k, None, None).await?;
                continue;
            }
            for configuration in &configurations {
                insert(c, release, item, version, *k, Some(configuration), None).await?;
            }
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    release_id: Uuid,
    item_id: Uuid,
    version_id: Uuid,
    kind: String,
    state: String,
    error: Option<String>,
    name: Option<String>,
    sha256: Option<Vec<u8>>,
    size: Option<i64>,
    device_id: Option<Uuid>,
    user_id: Option<Uuid>,
    user_name: Option<String>,
    device_name: Option<String>,
    updated_at: i64,
    configuration: Option<i64>,
    configuration_name: Option<String>,
    algo_set: Option<serde_json::Value>,
}

fn select(filter: &str) -> String {
    format!(
        "select o.id, o.release_id, o.item_id, o.version_id, o.kind, o.state, o.error,
                o.name, o.sha256, o.size, o.device_id, u.id as user_id, u.name as user_name,
                d.name as device_name, {} as updated_at,
                o.configuration, o.configuration_name, o.algo_set
           from outputs o
           join releases r on r.id = o.release_id
           join projects p on p.id = r.project_id
           left join devices d on d.id = o.device_id
           left join users u on u.id = d.user_id
          where p.org_id = $1 and {filter}
          order by r.submitted_at desc, o.kind = 'geometry' desc, o.id",
        ms("o.updated_at")
    )
}

fn read(row: Row, here: Uuid) -> Result<Output> {
    let bad = || Failure::internal("The server could not read a saved release file");
    let file = match (row.name, row.sha256, row.size) {
        (Some(name), Some(sha), Some(size)) => Some(OutputFile {
            name,
            file: FileRef {
                sha256: hex(&sha),
                size: size as u64,
            },
        }),
        _ => None,
    };
    Ok(Output {
        id: OutputId(row.id),
        release: ReleaseId(row.release_id),
        item: pdm_protocol::ItemId(row.item_id),
        version: pdm_protocol::VersionId(row.version_id),
        kind: OutputKind::parse(&row.kind).ok_or_else(bad)?,
        configuration: row.configuration.map(|id| OutputConfiguration {
            id: id as u64,
            name: row.configuration_name.unwrap_or_default(),
        }),
        set: row.algo_set.and_then(|v| serde_json::from_value(v).ok()),
        state: OutputState::parse(&row.state).ok_or_else(bad)?,
        error: row.error,
        file,
        made_by: match (row.user_id, row.user_name) {
            (Some(id), Some(name)) => Some(UserRef {
                id: UserId(id),
                name,
            }),
            _ => None,
        },
        made_on: row.device_name,
        made_on_device: row.device_id.map(DeviceId),
        here: row.device_id == Some(here),
        updated_at: row.updated_at,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 {
        return None;
    }
    (0..32)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok())
        .collect()
}

/// A release's outputs, or those of releases submitted from this
/// computer; the caller sees what their projects hold.
pub async fn list(s: &AppState, caller: &Caller, q: OutputQuery) -> Result<Vec<Output>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<Row> = match q.release {
        Some(r) => {
            let project: Option<Uuid> =
                sqlx::query_scalar("select project_id from releases where id = $1")
                    .bind(r.0)
                    .fetch_optional(&mut *c)
                    .await?;
            let project =
                project.ok_or_else(|| Failure::not_found("That release does not exist"))?;
            auth::role(&mut c, caller, ProjectId(project)).await?;
            sqlx::query_as(&select("o.release_id = $2"))
                .bind(caller.org.0)
                .bind(r.0)
                .fetch_all(&mut *c)
                .await?
        }
        // submitted from this computer, or by this person from one they
        // signed out of since (each sign-in is a new device); what their
        // role still lets them make
        None if q.here => {
            sqlx::query_as(&select(
                "(r.state = 'released' or (r.state = 'baking' and o.kind = 'geometry'))
             and (r.submitted_device = $2
              or (r.submitted_by = $3 and exists (
                    select 1 from devices sd
                     where sd.id = r.submitted_device and sd.revoked_at is not null)))
             and ($4 or exists (
                    select 1 from memberships m
                     where m.project_id = r.project_id and m.user_id = $3
                       and m.role <> 'viewer'))",
            ))
            .bind(caller.org.0)
            .bind(caller.device.0)
            .bind(caller.user.0)
            .bind(caller.admin)
            .fetch_all(&mut *c)
            .await?
        }
        None => {
            return Err(Failure::invalid(
                "Ask for the files of a release, or the files made on this computer",
            ));
        }
    };
    rows.into_iter().map(|r| read(r, caller.device.0)).collect()
}

/// An output as `set` reads it: its project, state, computer, whether it
/// went quiet, and the computer that submitted its release.
type SetRow = (
    Uuid,
    String,
    Option<Uuid>,
    bool,
    Option<Uuid>,
    Uuid,
    String,
    String,
    String,
);

/// An output moved on. Claiming it (making) takes it for this computer;
/// only that computer moves it on from there, unless it went quiet for
/// half an hour. Done takes its file; failed says why; pending again
/// retries it, from any computer.
pub async fn set(s: &AppState, caller: &Caller, p: SetOutput) -> Result<Output> {
    let mut tx = s.pool.begin().await?;
    let row: Option<SetRow> = sqlx::query_as(&format!(
        "select r.project_id, o.state, o.device_id,
                o.updated_at < now() - interval '{STALE_MINUTES} minutes',
                r.submitted_device, r.id, r.state, r.level, o.kind
           from outputs o join releases r on r.id = o.release_id
           join projects p on p.id = r.project_id
          where o.id = $1 and p.org_id = $2 for update of o"
    ))
    .bind(p.output.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((project, state, device, stale, submitted, release, release_state, level, kind)) = row
    else {
        return Err(Failure::not_found("That release file does not exist"));
    };
    let project = ProjectId(project);
    let release = ReleaseId(release);
    let geometry = kind == OutputKind::Geometry.as_str();
    let role = auth::role(&mut tx, caller, project).await?;
    auth::need(role, Role::Editor, "create release files")?;
    // a configuration's geometry is baked while its release waits for it;
    // every other output once the release is made
    let wanted = matches!(
        (release_state.as_str(), geometry),
        ("baking", true) | ("released", _)
    );
    if !wanted {
        return Err(Failure::conflict(match release_state.as_str() {
            "baking" => "The release is not ready yet, because its geometry is still being saved",
            "not_released" => "The release could not be made",
            _ => "The release is not ready yet",
        }));
    }
    if p.refuses && !(geometry && p.state == OutputState::Failed) {
        return Err(Failure::invalid(
            "Only geometry that could not be built can stop a release",
        ));
    }
    let now = OutputState::parse(&state)
        .ok_or_else(|| Failure::internal("The server could not read a saved release file"))?;
    if !now.may_become(p.state) {
        return Err(Failure::conflict(format!(
            "This release file is already {}",
            now.as_str()
        )));
    }
    let mine = device == Some(caller.device.0);
    let taking = p.state == OutputState::Making;
    match (now, taking) {
        (OutputState::Pending, true) => {}
        (OutputState::Making | OutputState::Uploading, true) if mine || stale => {}
        (OutputState::Making | OutputState::Uploading, true) => {
            return Err(Failure::conflict("Another computer is creating this file"));
        }
        (OutputState::Failed, false) if p.state == OutputState::Pending => {}
        // failed before anyone took it: only by the computer that makes it
        (OutputState::Pending, false) if submitted == Some(caller.device.0) => {}
        (OutputState::Pending, false) => {
            return Err(Failure::conflict(
                "Only the computer that submitted the release can create its files",
            ));
        }
        _ if !mine => return Err(Failure::conflict("Another computer is creating this file")),
        _ => {}
    }
    let file = match (p.state, &p.file) {
        (OutputState::Done, Some(f)) => {
            let sha = unhex(&f.file.sha256)
                .ok_or_else(|| Failure::invalid("The hash of a file must be 64 hex digits"))?;
            let name = f.name.trim();
            if !pdm_protocol::output_name_ok(name) {
                return Err(Failure::invalid(
                    "A release file needs a name that is different from the item's",
                ));
            }
            // a served store: the file into place first
            crate::ops::store::place_output(s, &mut tx, caller, p.output.0, name, &f.file).await?;
            Some((name.to_owned(), sha, f.file.size as i64))
        }
        (OutputState::Done, None) => {
            return Err(Failure::invalid(
                "A finished release file must be sent with its file",
            ));
        }
        _ => None,
    };
    let error = match p.state {
        OutputState::Failed => Some(
            p.error
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .unwrap_or("The file could not be created")
                .to_owned(),
        ),
        _ => None,
    };
    sqlx::query(
        "update outputs set state = $2, error = $3,
                device_id = case when $2 = 'making' then $4 when $2 = 'pending' then null
                                 else device_id end,
                name = coalesce($5, name), sha256 = coalesce($6, sha256),
                size = coalesce($7, size), updated_at = now()
          where id = $1",
    )
    .bind(p.output.0)
    .bind(p.state.as_str())
    .bind(error)
    .bind(caller.device.0)
    .bind(file.as_ref().map(|f| f.0.clone()))
    .bind(file.as_ref().map(|f| f.1.clone()))
    .bind(file.as_ref().map(|f| f.2))
    .execute(&mut *tx)
    .await?;
    let row: Row = sqlx::query_as(&select("o.id = $2"))
        .bind(caller.org.0)
        .bind(p.output.0)
        .fetch_one(&mut *tx)
        .await?;
    let out = read(row, caller.device.0)?;
    if matches!(p.state, OutputState::Done | OutputState::Failed) {
        caller
            .audit(
                &mut tx,
                "output.set",
                p.output.0,
                serde_json::json!({"state": p.state, "kind": out.kind}),
            )
            .await?;
    }
    caller
        .emit(
            &mut tx,
            Some(project),
            Event::OutputChanged {
                output: out.clone(),
            },
        )
        .await?;
    // a baking release is decided by its geometry: made
    // once every configuration is baked, not made when one does not build
    if geometry && release_state == "baking" {
        let level = Level::parse(&level)
            .ok_or_else(|| Failure::internal("The server could not read a saved release level"))?;
        if p.state == OutputState::Failed && p.refuses {
            // a set of an algorithmic part's arguments by its values
            let named = out
                .configuration
                .as_ref()
                .map(|c| c.name.clone())
                .or_else(|| {
                    out.set.as_ref().map(|s| match &s.part_number {
                        Some(n) => n.clone(),
                        None if s.label.is_empty() => "Default values".into(),
                        None => s.label.clone(),
                    })
                });
            let why = match (named, &out.error) {
                (Some(c), Some(e)) => format!("{c} doesn't build: {e}"),
                (Some(c), None) => format!("{c} doesn't build"),
                (None, e) => e
                    .clone()
                    .unwrap_or_else(|| "The model could not be built".into()),
            };
            super::lifecycle::not_released(&mut tx, caller, release, project, &why).await?;
        } else if p.state == OutputState::Done {
            let left: i64 = sqlx::query_scalar(
                "select count(*) from outputs
                  where release_id = $1 and kind = 'geometry' and state <> 'done'",
            )
            .bind(release.0)
            .fetch_one(&mut *tx)
            .await?;
            if left == 0 {
                super::lifecycle::baked(&mut tx, caller, release, project, level).await?;
            }
        }
    }
    tx.commit().await?;
    Ok(out)
}
