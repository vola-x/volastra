//! What clients find in the store, which the server never reads: versions it
//! has no record of, so files written but never
//! committed can be swept, and files that differ from their hash, told to
//! every computer that may hold a good copy to put back.

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use crate::ops::items::item_ctx;
use pdm_protocol::methods::{Done, OnVersion, UNKNOWN_MAX, Versions};
use pdm_protocol::{DeviceRef, Event, ItemId, VersionId};
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

/// Which of `versions` are no version of the org's, whatever project they
/// would be in: an id says nothing of what it names, so anyone in the org
/// may ask.
pub async fn unknown(s: &AppState, caller: &Caller, p: Versions) -> Result<Vec<VersionId>> {
    if p.versions.len() > UNKNOWN_MAX {
        return Err(Failure::invalid(format!(
            "You can ask about at most {UNKNOWN_MAX} versions at a time"
        )));
    }
    let ids: Vec<Uuid> = p.versions.iter().map(|v| v.0).collect();
    let known: Vec<Uuid> = sqlx::query_scalar(
        "select v.id from versions v
           join items i on i.id = v.item_id join projects p on p.id = i.project_id
          where v.id = any($1) and p.org_id = $2",
    )
    .bind(&ids)
    .bind(caller.org.0)
    .fetch_all(&s.pool)
    .await?;
    let known: HashSet<Uuid> = known.into_iter().collect();
    Ok(p.versions
        .into_iter()
        .filter(|v| !known.contains(&v.0))
        .collect())
}

/// A version's file in the store differs from its hash, as this computer
/// found.
pub async fn bad(s: &AppState, caller: &Caller, p: OnVersion) -> Result<Done> {
    tell(s, caller, p.version, true).await
}

/// This computer put a version's file back from its cache: into a folder
/// store itself, or into a served one through its upload, which the server
/// copies into place here.
pub async fn put_back(s: &AppState, caller: &Caller, p: OnVersion) -> Result<Done> {
    place_put_back(s, caller, p.version).await?;
    tell(s, caller, p.version, false).await
}

/// Told to the version's project, as anyone in it may hold a copy.
async fn tell(s: &AppState, caller: &Caller, version: VersionId, bad: bool) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let item: Option<Uuid> = sqlx::query_scalar("select item_id from versions where id = $1")
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(item) = item else {
        return Err(Failure::not_found("That version does not exist"));
    };
    let item = ItemId(item);
    let ctx = item_ctx(&mut tx, caller, item).await?;
    let name: String = sqlx::query_scalar("select name from devices where id = $1")
        .bind(caller.device.0)
        .fetch_one(&mut *tx)
        .await?;
    let device = DeviceRef {
        id: caller.device,
        name,
    };
    let (action, event) = if bad {
        (
            "store.bad",
            Event::FileBad {
                item,
                version,
                device,
            },
        )
    } else {
        (
            "store.put_back",
            Event::FilePutBack {
                item,
                version,
                device,
            },
        )
    };
    caller
        .audit(&mut tx, action, version.0, json!({"item": item}))
        .await?;
    caller.emit(&mut tx, Some(ctx.project), event).await?;
    tx.commit().await?;
    Ok(Done {})
}

// ------------------------------------------------- the served store

use crate::auth;
use crate::db::{hex, sha256_from_hex};
use crate::s3::{S3, STAGING};
use pdm_protocol::methods::{
    FileUrl, PartUrl, URLS_MAX, Upload, UploadAsk, UploadPurpose, UploadTarget, Uploaded, UrlsAsk,
};
use pdm_protocol::{Chunks, ErrorCode, FileRef, Role, UploadId};
use sqlx::PgConnection;
use std::collections::HashMap;
use std::time::Duration;

/// How long a URL to fetch a file is good for: a slow fetch asks again.
const GET_LIFE: Duration = Duration::from_secs(15 * 60);
/// How long a URL to send a file is good for: an hour of a slow uplink.
const PUT_LIFE: Duration = Duration::from_secs(60 * 60);
/// A file this big or smaller is sent whole, in one PUT.
pub const WHOLE_UP_TO: u64 = 16 << 20;
/// The parts a bigger file is sent in (S3 takes 5 MiB at least, but the
/// last).
pub const PART: u64 = 8 << 20;
/// The most files one upload takes.
const FILES_MAX: usize = 64;
/// An upload never placed is let go after this long: a server restored
/// from an older backup calls its newest versions unknown, and their files
/// must outlive that mistake (as a folder store's `SWEPT_KEPT`).
const UNPLACED_KEPT: Duration = Duration::from_secs(30 * 86_400);

fn bucket(s: &AppState) -> Result<&S3> {
    s.store.as_ref().ok_or_else(|| {
        Failure::invalid(
            "This server keeps its files in a shared folder, which each computer opens directly",
        )
    })
}

/// A file's name in a version's folder: one name, no folders, nothing
/// hidden.
fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control())
}

/// Where a committed file is in the bucket: the folder store's layout.
pub fn key(item: ItemId, version: VersionId, name: &str) -> String {
    format!("{}/{}/{name}", item.0, version.0)
}

fn staged_key(upload: Uuid, name: &str) -> String {
    format!("{STAGING}/{upload}/{name}")
}

fn s3_failed(e: crate::s3::S3Error) -> Failure {
    log::warn!("{e}");
    Failure::internal(format!("The store did not respond correctly: {e}"))
}

/// Where to fetch each of `p.files` from, any range of it.
pub async fn urls(s: &AppState, caller: &Caller, p: UrlsAsk) -> Result<Vec<FileUrl>> {
    let bucket = bucket(s)?;
    if p.files.len() > URLS_MAX {
        return Err(Failure::invalid(format!(
            "You can ask for at most {URLS_MAX} files at a time"
        )));
    }
    if let Some(f) = p.files.iter().find(|f| !name_ok(&f.name)) {
        return Err(Failure::invalid(format!(
            "{} is not a valid file name",
            f.name
        )));
    }
    let mut c = s.pool.acquire().await?;
    let ids: Vec<Uuid> = p
        .files
        .iter()
        .map(|f| f.version.0)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let items: HashMap<Uuid, Uuid> =
        sqlx::query_as::<_, (Uuid, Uuid)>("select id, item_id from versions where id = any($1)")
            .bind(&ids)
            .fetch_all(&mut *c)
            .await?
            .into_iter()
            .collect();
    let mut seen = HashSet::new();
    for item in items.values() {
        if seen.insert(*item) {
            item_ctx(&mut c, caller, ItemId(*item)).await?;
        }
    }
    let chunks: HashMap<(Uuid, String), Chunks> =
        sqlx::query_as::<_, (Uuid, String, i64, sqlx::types::Json<Vec<String>>)>(
            "select version_id, name, chunk_size, chunks from file_chunks
              where version_id = any($1)",
        )
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(|(v, n, size, sha)| {
            (
                (v, n),
                Chunks {
                    size: size as u64,
                    sha256: sha.0,
                },
            )
        })
        .collect();
    let mut out = Vec::with_capacity(p.files.len());
    for f in p.files {
        let Some(item) = items.get(&f.version.0) else {
            return Err(Failure::not_found("That version does not exist"));
        };
        let url = bucket.presign(
            "GET",
            &key(ItemId(*item), f.version, &f.name),
            &[],
            GET_LIFE,
        );
        out.push(FileUrl {
            chunks: chunks.get(&(f.version.0, f.name.clone())).cloned(),
            version: f.version,
            name: f.name,
            url,
            expires_in: GET_LIFE.as_secs(),
        });
    }
    Ok(out)
}

#[derive(sqlx::FromRow, Clone)]
struct StagedRow {
    upload_id: Uuid,
    name: String,
    sha256: Vec<u8>,
    size: i64,
    chunk_size: Option<i64>,
    chunks: Option<sqlx::types::Json<Vec<String>>>,
    multipart_id: Option<String>,
    part_size: Option<i64>,
    staged: bool,
}

const STAGED_SELECT: &str = "select f.upload_id, f.name, f.sha256, f.size, f.chunk_size, f.chunks,
        f.multipart_id, f.part_size, f.staged_at is not null as staged
   from upload_files f";

/// Where to send a version's files, an output's or a good copy's: a staging
/// place, never the version's own. Asked again by the
/// same computer for the same version and files, the same upload, with
/// fresh URLs and what is there already said done.
pub async fn upload(s: &AppState, caller: &Caller, p: UploadAsk) -> Result<Upload> {
    let bucket = bucket(s)?;
    if p.files.is_empty() || p.files.len() > FILES_MAX {
        return Err(Failure::invalid(format!(
            "An upload must have between 1 and {FILES_MAX} files"
        )));
    }
    let mut names = HashSet::new();
    for f in &p.files {
        if !name_ok(&f.name) || !names.insert(f.name.as_str()) {
            return Err(Failure::invalid(format!(
                "{} is not a valid file name, or it is listed twice",
                f.name
            )));
        }
        if sha256_from_hex(&f.file.sha256).is_none() {
            return Err(Failure::invalid("The hash of a file must be 64 hex digits"));
        }
    }
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, p.project).await?;
    auth::need(role, Role::Editor, "add files to the store")?;
    let in_project: Option<Uuid> = sqlx::query_scalar("select project_id from items where id = $1")
        .bind(p.item.0)
        .fetch_optional(&mut *tx)
        .await?;
    if in_project.is_some_and(|pr| pr != p.project.0) {
        return Err(Failure::forbidden("That item is in another project"));
    }
    let of: Option<Uuid> = sqlx::query_scalar("select item_id from versions where id = $1")
        .bind(p.version.0)
        .fetch_optional(&mut *tx)
        .await?;
    match (p.purpose, of) {
        (UploadPurpose::Commit, Some(_)) => {
            return Err(Failure::new(
                ErrorCode::WriteOnce,
                "That version has already been committed, so its files cannot be changed",
            ));
        }
        (UploadPurpose::Commit, None) => {}
        (_, Some(item)) if item == p.item.0 => {}
        (_, _) => return Err(Failure::not_found("That item does not have that version")),
    }
    let purpose = purpose_str(p.purpose);
    // the same computer asking again for the same files: the same upload
    let was: Option<Uuid> = sqlx::query_scalar(
        "select id from uploads
          where version_id = $1 and device_id = $2 and purpose = $3 and placed_at is null
          order by created_at desc limit 1",
    )
    .bind(p.version.0)
    .bind(caller.device.0)
    .bind(purpose)
    .fetch_optional(&mut *tx)
    .await?;
    let mut upload = None;
    if let Some(id) = was {
        let rows: Vec<StagedRow> =
            sqlx::query_as(&format!("{STAGED_SELECT} where f.upload_id = $1"))
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        let same = rows.len() == p.files.len()
            && p.files.iter().all(|f| {
                rows.iter().any(|r| {
                    r.name == f.name
                        && hex(&r.sha256) == f.file.sha256
                        && r.size as u64 == f.file.size
                })
            });
        if same {
            upload = Some((id, rows));
        } else {
            drop_upload(bucket, &mut tx, id).await?;
        }
    }
    let (id, rows) = match upload {
        Some(u) => u,
        None => {
            let id = UploadId::new().0;
            sqlx::query(
                "insert into uploads (id, org_id, project_id, item_id, version_id, purpose,
                                      by_user, device_id)
                 values ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(id)
            .bind(caller.org.0)
            .bind(p.project.0)
            .bind(p.item.0)
            .bind(p.version.0)
            .bind(purpose)
            .bind(caller.user.0)
            .bind(caller.device.0)
            .execute(&mut *tx)
            .await?;
            let mut rows = Vec::with_capacity(p.files.len());
            for f in &p.files {
                let sha = sha256_from_hex(&f.file.sha256)
                    .expect("checked above")
                    .to_vec();
                let multipart_id = if f.file.size > WHOLE_UP_TO {
                    Some(
                        bucket
                            .begin_parts(&staged_key(id, &f.name))
                            .await
                            .map_err(s3_failed)?,
                    )
                } else {
                    None
                };
                let part_size = multipart_id.as_ref().map(|_| PART as i64);
                sqlx::query(
                    "insert into upload_files (upload_id, name, sha256, size, chunk_size,
                                               chunks, multipart_id, part_size)
                     values ($1, $2, $3, $4, $5, $6, $7, $8)",
                )
                .bind(id)
                .bind(&f.name)
                .bind(&sha)
                .bind(f.file.size as i64)
                .bind(f.chunks.as_ref().map(|c| c.size as i64))
                .bind(
                    f.chunks
                        .as_ref()
                        .map(|c| sqlx::types::Json(c.sha256.clone())),
                )
                .bind(&multipart_id)
                .bind(part_size)
                .execute(&mut *tx)
                .await?;
                rows.push(StagedRow {
                    upload_id: id,
                    name: f.name.clone(),
                    sha256: sha,
                    size: f.file.size as i64,
                    chunk_size: f.chunks.as_ref().map(|c| c.size as i64),
                    chunks: f
                        .chunks
                        .as_ref()
                        .map(|c| sqlx::types::Json(c.sha256.clone())),
                    multipart_id,
                    part_size,
                    staged: false,
                });
            }
            (id, rows)
        }
    };
    tx.commit().await?;
    let files = rows
        .iter()
        .map(|r| {
            let key = staged_key(id, &r.name);
            let size = r.size as u64;
            let parts = match (&r.multipart_id, r.part_size) {
                _ if r.staged => Vec::new(),
                (Some(mid), Some(part)) => {
                    let part = part as u64;
                    (0..size.div_ceil(part))
                        .map(|i| {
                            let from = i * part;
                            PartUrl {
                                number: i as u32 + 1,
                                from,
                                len: part.min(size - from),
                                url: bucket.presign(
                                    "PUT",
                                    &key,
                                    &[
                                        ("partNumber", (i + 1).to_string()),
                                        ("uploadId", mid.clone()),
                                    ],
                                    PUT_LIFE,
                                ),
                            }
                        })
                        .collect()
                }
                _ => vec![PartUrl {
                    number: 0,
                    from: 0,
                    len: size,
                    url: bucket.presign("PUT", &key, &[], PUT_LIFE),
                }],
            };
            UploadTarget {
                name: r.name.clone(),
                parts,
                done: r.staged,
            }
        })
        .collect();
    Ok(Upload {
        id: UploadId(id),
        files,
    })
}

fn purpose_str(p: UploadPurpose) -> &'static str {
    match p {
        UploadPurpose::Commit => "commit",
        UploadPurpose::Output => "output",
        UploadPurpose::PutBack => "put_back",
    }
}

/// An upload's files sent: parts joined, each file's size checked, staged.
pub async fn uploaded(s: &AppState, caller: &Caller, p: Uploaded) -> Result<Done> {
    let bucket = bucket(s)?;
    let mut c = s.pool.acquire().await?;
    let mine: Option<bool> = sqlx::query_scalar(
        "select placed_at is null from uploads where id = $1 and device_id = $2 and org_id = $3",
    )
    .bind(p.upload.0)
    .bind(caller.device.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    match mine {
        None => {
            return Err(Failure::not_found(
                "That upload was not started on this computer",
            ));
        }
        Some(false) => return Ok(Done {}),
        Some(true) => {}
    }
    let rows: Vec<StagedRow> = sqlx::query_as(&format!("{STAGED_SELECT} where f.upload_id = $1"))
        .bind(p.upload.0)
        .fetch_all(&mut *c)
        .await?;
    for f in &p.files {
        let Some(r) = rows.iter().find(|r| r.name == f.name) else {
            return Err(Failure::invalid(format!(
                "{} is not part of this upload",
                f.name
            )));
        };
        if r.staged {
            continue;
        }
        let key = staged_key(r.upload_id, &r.name);
        if let (Some(mid), Some(part)) = (&r.multipart_id, r.part_size) {
            let parts = (r.size as u64).div_ceil(part as u64) as usize;
            if f.etags.len() != parts {
                return Err(Failure::invalid(format!(
                    "{} was sent in {parts} parts. Send the ETag of each one.",
                    r.name
                )));
            }
            bucket
                .complete_parts(&key, mid, &f.etags)
                .await
                .map_err(s3_failed)?;
        }
        let there = bucket.head(&key).await.map_err(s3_failed)?;
        if there != Some(r.size as u64) {
            return Err(Failure::invalid(format!(
                "{} arrived {}, but it should be {} bytes. Send it again.",
                r.name,
                there.map_or("not at all".to_owned(), |n| format!("at {n} bytes")),
                r.size
            )));
        }
        sqlx::query("update upload_files set staged_at = now() where upload_id = $1 and name = $2")
            .bind(r.upload_id)
            .bind(&r.name)
            .execute(&mut *c)
            .await?;
    }
    Ok(Done {})
}

/// The staged files of `version` this computer sent for `purpose`, each
/// wanted one found by its hash and size; refused while one is missing.
async fn staged_for(
    c: &mut PgConnection,
    caller: &Caller,
    version: VersionId,
    purpose: UploadPurpose,
    wanted: &[&FileRef],
) -> Result<(Uuid, Vec<StagedRow>)> {
    let upload: Option<Uuid> = sqlx::query_scalar(
        "select id from uploads
          where version_id = $1 and device_id = $2 and purpose = $3 and placed_at is null
          order by created_at desc limit 1",
    )
    .bind(version.0)
    .bind(caller.device.0)
    .bind(purpose_str(purpose))
    .fetch_optional(&mut *c)
    .await?;
    let missing = || {
        Failure::invalid(
            "Some files of this version are not in the store yet. Send them first (store.upload).",
        )
    };
    let Some(upload) = upload else {
        return Err(missing());
    };
    let rows: Vec<StagedRow> = sqlx::query_as(&format!("{STAGED_SELECT} where f.upload_id = $1"))
        .bind(upload)
        .fetch_all(&mut *c)
        .await?;
    for w in wanted {
        let found = rows
            .iter()
            .any(|r| r.staged && hex(&r.sha256) == w.sha256 && r.size as u64 == w.size);
        if !found {
            return Err(missing());
        }
    }
    Ok((upload, rows.into_iter().filter(|r| r.staged).collect()))
}

/// Copies an upload's staged files into `item`'s `version`, each checked
/// there at its size, and keeps their pieces' hashes.
async fn copy_in(
    bucket: &S3,
    c: &mut PgConnection,
    item: ItemId,
    version: VersionId,
    rows: &[StagedRow],
    keep_chunks: bool,
) -> Result<()> {
    for r in rows {
        let to = key(item, version, &r.name);
        bucket
            .copy(&staged_key(r.upload_id, &r.name), &to)
            .await
            .map_err(s3_failed)?;
        if bucket.head(&to).await.map_err(s3_failed)? != Some(r.size as u64) {
            return Err(Failure::internal(format!(
                "Part of {} did not arrive in the store",
                r.name
            )));
        }
        if keep_chunks && let (Some(size), Some(chunks)) = (r.chunk_size, &r.chunks) {
            sqlx::query(
                "insert into file_chunks (version_id, name, chunk_size, chunks)
                 values ($1, $2, $3, $4) on conflict do nothing",
            )
            .bind(version.0)
            .bind(&r.name)
            .bind(size)
            .bind(chunks)
            .execute(&mut *c)
            .await?;
        }
    }
    Ok(())
}

/// A commit's files into place from this computer's upload, and its record
/// beside them, before the commit's transaction ends:
/// a committed version's files are always there. `record` is the version
/// as the store keeps it (`version.json`), so an index can be rebuilt from
/// the bucket alone. Nothing on a folder store.
pub(crate) async fn place_commit(
    s: &AppState,
    c: &mut PgConnection,
    caller: &Caller,
    item: ItemId,
    version: VersionId,
    wanted: &[&FileRef],
    record: serde_json::Value,
) -> Result<()> {
    let Some(bucket) = &s.store else {
        return Ok(());
    };
    let (upload, rows) = staged_for(c, caller, version, UploadPurpose::Commit, wanted).await?;
    copy_in(bucket, c, item, version, &rows, true).await?;
    let body = serde_json::to_vec_pretty(&record).expect("a record writes");
    bucket
        .put(
            &key(item, version, "version.json"),
            body.into(),
            "application/json",
        )
        .await
        .map_err(s3_failed)?;
    sqlx::query("update uploads set placed_at = now() where id = $1")
        .bind(upload)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// An output's file into place as `outputs.set` makes it done: from this
/// computer's upload, or found there already (a version's thumbnail, a
/// configuration baked for an earlier release). Nothing on a folder store.
pub(crate) async fn place_output(
    s: &AppState,
    c: &mut PgConnection,
    caller: &Caller,
    output: Uuid,
    name: &str,
    file: &FileRef,
) -> Result<()> {
    let Some(bucket) = &s.store else {
        return Ok(());
    };
    let (item, version): (Uuid, Uuid) =
        sqlx::query_as("select item_id, version_id from outputs where id = $1")
            .bind(output)
            .fetch_one(&mut *c)
            .await?;
    let (item, version) = (ItemId(item), VersionId(version));
    let there = bucket
        .head(&key(item, version, name))
        .await
        .map_err(s3_failed)?;
    // what a version keeps as its own is never written over: a release's
    // thumbnail is the version's, a baked configuration the same for every
    // release of it, and the queue answers the copy it fetched from here
    let own = matches!(
        name,
        "thumbnail.png" | "picture.png" | "features.json" | "version.json"
    ) || name.starts_with("item.")
        || pdm_protocol::is_baked_name(name);
    if own && let Some(n) = there {
        return if n == file.size {
            Ok(())
        } else {
            Err(Failure::new(
                ErrorCode::WriteOnce,
                format!("{name} is part of a committed version and cannot be changed"),
            ))
        };
    }
    // anything else is the file this computer sent, copied over whatever
    // an attempt that stopped left (a STEP or PDF made again differs)
    match staged_for(c, caller, version, UploadPurpose::Output, &[file]).await {
        Ok((upload, rows)) => {
            let rows: Vec<StagedRow> = rows
                .into_iter()
                .filter(|r| r.name == name && hex(&r.sha256) == file.sha256)
                .collect();
            copy_in(bucket, c, item, version, &rows, false).await?;
            sqlx::query("update uploads set placed_at = now() where id = $1")
                .bind(upload)
                .execute(&mut *c)
                .await?;
            Ok(())
        }
        // placed by an earlier try of this very output, its upload swept
        Err(_) if there == Some(file.size) => Ok(()),
        Err(e) => Err(e),
    }
}

/// A good copy of a version's file put back from this computer's upload:
/// only where the store's is missing, the wrong size, or was reported bad,
/// never over a good one on a computer's word.
async fn place_put_back(s: &AppState, caller: &Caller, version: VersionId) -> Result<()> {
    let Some(bucket) = &s.store else {
        return Ok(());
    };
    let mut c = s.pool.acquire().await?;
    let (item, sha, size): (Uuid, Vec<u8>, i64) =
        sqlx::query_as("select item_id, file_sha256, file_size from versions where id = $1")
            .bind(version.0)
            .fetch_one(&mut *c)
            .await?;
    let item = ItemId(item);
    let want = FileRef {
        sha256: hex(&sha),
        size: size as u64,
    };
    let (upload, rows) =
        staged_for(&mut c, caller, version, UploadPurpose::PutBack, &[&want]).await?;
    let rows: Vec<StagedRow> = rows
        .into_iter()
        .filter(|r| r.sha256 == sha && r.size == size)
        .collect();
    let Some(row) = rows.first() else {
        return Err(Failure::invalid("That file belongs to another version"));
    };
    let there = bucket
        .head(&key(item, version, &row.name))
        .await
        .map_err(s3_failed)?;
    // a report open: the version said bad since it was last put back
    // (events name their kind under "kind"); a rare ask, so the events are
    // read without an index of their own
    let reported: bool = sqlx::query_scalar(
        "select coalesce(max(seq) filter (where event ->> 'kind' = 'file_bad'), 0)
              > coalesce(max(seq) filter (where event ->> 'kind' = 'file_put_back'), 0)
           from events
          where event ->> 'version' = $1
            and event ->> 'kind' in ('file_bad', 'file_put_back')",
    )
    .bind(version.0.to_string())
    .fetch_one(&mut *c)
    .await?;
    if there == Some(size as u64) && !reported {
        return Err(Failure::conflict(
            "The store already has a good copy of this file, so it was kept",
        ));
    }
    copy_in(bucket, &mut c, item, version, &rows[..1], false).await?;
    sqlx::query("update uploads set placed_at = now() where id = $1")
        .bind(upload)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Lets an upload go: its parts abandoned, its staging copies and its rows
/// removed.
async fn drop_upload(bucket: &S3, c: &mut PgConnection, upload: Uuid) -> Result<()> {
    let rows: Vec<StagedRow> = sqlx::query_as(&format!("{STAGED_SELECT} where f.upload_id = $1"))
        .bind(upload)
        .fetch_all(&mut *c)
        .await?;
    for r in &rows {
        let key = staged_key(upload, &r.name);
        if let (Some(mid), false) = (&r.multipart_id, r.staged) {
            bucket.abort_parts(&key, mid).await.map_err(s3_failed)?;
        }
        bucket.delete(&key).await.map_err(s3_failed)?;
    }
    sqlx::query("delete from uploads where id = $1")
        .bind(upload)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Every hour: the staging copies of uploads placed go, and uploads never
/// placed go after [`UNPLACED_KEPT`].
pub fn sweep_every_hour(pool: sqlx::PgPool, bucket: S3) {
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(Duration::from_secs(3600));
        loop {
            hourly.tick().await;
            let gone: std::result::Result<Vec<Uuid>, sqlx::Error> = sqlx::query_scalar(
                "select id from uploads
                  where placed_at is not null
                     or created_at < now() - make_interval(secs => $1)
                  limit 1000",
            )
            .bind(UNPLACED_KEPT.as_secs_f64())
            .fetch_all(&pool)
            .await;
            let gone = match gone {
                Ok(g) => g,
                Err(e) => {
                    log::warn!("the store's uploads could not be swept: {e}");
                    continue;
                }
            };
            for upload in gone {
                let swept = async {
                    let mut c = pool.acquire().await?;
                    drop_upload(&bucket, &mut c, upload).await
                };
                if let Err(e) = swept.await {
                    log::warn!("upload {upload} could not be swept: {}", e.message);
                }
            }
        }
    });
}
