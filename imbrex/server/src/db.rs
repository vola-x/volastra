//! The schema, brought up to date at start ([`migrate`]), and the small
//! conversions every query needs (hashes as hex, times as milliseconds).

use sqlx::PgPool;

/// The migrations, in order: `(version, name, SQL)`. A new one is appended,
/// never edited once released.
const MIGRATIONS: &[(i32, &str, &str)] = &[
    (1, "initial", include_str!("../migrations/0001_initial.sql")),
    (2, "events", include_str!("../migrations/0002_events.sql")),
    (
        3,
        "lifecycle",
        include_str!("../migrations/0003_lifecycle.sql"),
    ),
    (4, "outputs", include_str!("../migrations/0004_outputs.sql")),
    (
        5,
        "item_folders",
        include_str!("../migrations/0005_item_folders.sql"),
    ),
    (
        6,
        "store_location",
        include_str!("../migrations/0006_store_location.sql"),
    ),
    (
        7,
        "branch_deleted",
        include_str!("../migrations/0007_branch_deleted.sql"),
    ),
    (
        8,
        "output_picture",
        include_str!("../migrations/0008_output_picture.sql"),
    ),
    (
        9,
        "bookmarks",
        include_str!("../migrations/0009_bookmarks.sql"),
    ),
    (
        10,
        "item_current",
        include_str!("../migrations/0010_item_current.sql"),
    ),
    (
        11,
        "bend_tables",
        include_str!("../migrations/0011_bend_tables.sql"),
    ),
    (
        12,
        "output_dxf",
        include_str!("../migrations/0012_output_dxf.sql"),
    ),
    (
        13,
        "configurations",
        include_str!("../migrations/0013_configurations.sql"),
    ),
    (
        14,
        "sheet_library",
        include_str!("../migrations/0014_sheet_library.sql"),
    ),
    (
        15,
        "property_templates",
        include_str!("../migrations/0015_property_templates.sql"),
    ),
    (
        16,
        "served_store",
        include_str!("../migrations/0016_served_store.sql"),
    ),
    (
        17,
        "invites",
        include_str!("../migrations/0017_invites.sql"),
    ),
    (
        18,
        "device_runs",
        include_str!("../migrations/0018_device_runs.sql"),
    ),
    (
        19,
        "device_link",
        include_str!("../migrations/0019_device_link.sql"),
    ),
    (
        20,
        "approved_by",
        include_str!("../migrations/0020_approved_by.sql"),
    ),
    (
        21,
        "entity_templates",
        include_str!("../migrations/0021_entity_templates.sql"),
    ),
    (
        22,
        "algorithmic_sets",
        include_str!("../migrations/0022_algorithmic_sets.sql"),
    ),
    (
        23,
        "part_numbers",
        include_str!("../migrations/0023_part_numbers.sql"),
    ),
    (
        24,
        "release_line_messages",
        include_str!("../migrations/0024_release_line_messages.sql"),
    ),
    (
        25,
        "item_uids",
        include_str!("../migrations/0025_item_uids.sql"),
    ),
    (
        26,
        "number_holders",
        include_str!("../migrations/0026_number_holders.sql"),
    ),
    (
        27,
        "interfaces",
        include_str!("../migrations/0027_interfaces.sql"),
    ),
    (
        28,
        "materials",
        include_str!("../migrations/0028_materials.sql"),
    ),
    (29, "merges", include_str!("../migrations/0029_merges.sql")),
];

/// The schema this server brings a database to: its last migration's.
pub const SCHEMA: i32 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// Any number that keeps two servers starting at once from migrating
/// together (`pg_advisory_xact_lock`).
const MIGRATION_LOCK: i64 = 0x7064_6d5f_6c6f_636b;

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(
        "the database was migrated by a newer {PDM} (schema {found}, this server knows {known}); update this server", PDM = cad_brand::PDM
    )]
    Newer { found: i32, known: i32 },
}

/// Applies the migrations `pool`'s database lacks, in one transaction.
/// Refuses a database a newer server has migrated.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    let mut tx = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock($1)")
        .bind(MIGRATION_LOCK)
        .execute(&mut *tx)
        .await?;
    renamed(&mut tx).await?;
    sqlx::raw_sql(
        "create table if not exists pdm_migrations (
             version    integer primary key,
             name       text not null,
             applied_at timestamptz not null default now()
         )",
    )
    .execute(&mut *tx)
    .await?;
    renumbered(&mut tx).await?;
    let done: Vec<i32> = sqlx::query_scalar("select version from pdm_migrations")
        .fetch_all(&mut *tx)
        .await?;
    let known = MIGRATIONS.last().map_or(0, |m| m.0);
    if let Some(&found) = done.iter().max()
        && found > known
    {
        return Err(MigrateError::Newer { found, known });
    }
    for &(version, name, sql) in MIGRATIONS {
        if done.contains(&version) {
            continue;
        }
        log::info!("migrating the database to schema {version} ({name})");
        sqlx::raw_sql(sql).execute(&mut *tx).await?;
        sqlx::query("insert into pdm_migrations (version, name) values ($1, $2)")
            .bind(version)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Gives a database from before 2026-12-24 the names the migrations have
/// now: the table they are recorded in, and the functions its triggers call,
/// inside which the older name is too (a refusal's text). A trigger keeps
/// its function through a rename.
async fn renamed(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), sqlx::Error> {
    let old = cad_brand::older::PDM;
    let there: bool = sqlx::query_scalar("select to_regclass($1) is not null")
        .bind(format!("{old}_migrations"))
        .fetch_one(&mut **tx)
        .await?;
    if !there {
        return Ok(());
    }
    log::info!("the database's functions and migrations get their newer names");
    sqlx::raw_sql(&format!(
        "alter table {old}_migrations rename to pdm_migrations;
         alter index {old}_migrations_pkey rename to pdm_migrations_pkey;
         do $rename$
         declare f record;
         begin
             for f in
                 select oid::regprocedure as called, proname from pg_proc
                 where pronamespace = current_schema()::regnamespace
                   and proname like '{old}\\_%'
             loop
                 execute format('alter function %s rename to %I',
                     f.called, replace(f.proname, '{old}', 'pdm'));
             end loop;
             for f in
                 select pg_get_functiondef(oid) as def from pg_proc
                 where pronamespace = current_schema()::regnamespace
                   and prosrc like '%{old}%'
             loop
                 execute replace(f.def, '{old}', 'pdm');
             end loop;
         end $rename$;"
    ))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Puts each migration a database records at the number it has here. Two
/// branches each made a migration 8 (output_picture; bookmarks, with
/// item_current 9), merged as 8, 9 and 10: a database either branch
/// migrated records its own numbers, and read by number alone one
/// migration would be skipped and another run twice. Moved through
/// negative numbers, as the versions are a primary key.
async fn renumbered(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<(), sqlx::Error> {
    for &(version, name, _) in MIGRATIONS {
        sqlx::query(
            "update pdm_migrations set version = -version
             where name = $1 and version <> $2 and version > 0",
        )
        .bind(name)
        .bind(version)
        .execute(&mut **tx)
        .await?;
    }
    for &(version, name, _) in MIGRATIONS {
        let moved =
            sqlx::query("update pdm_migrations set version = $2 where name = $1 and version < 0")
                .bind(name)
                .bind(version)
                .execute(&mut **tx)
                .await?;
        if moved.rows_affected() > 0 {
            log::info!("the database's migration {name} is schema {version} now");
        }
    }
    Ok(())
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

/// A SHA-256 from its 64 hex digits (either case), or none.
pub fn sha256_from_hex(s: &str) -> Option<[u8; 32]> {
    let s = s.as_bytes();
    if s.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, pair) in s.chunks(2).enumerate() {
        out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

/// A `timestamptz` column as milliseconds since the Unix epoch, for a select
/// list: `ms("v.created_at")`.
pub fn ms(column: &str) -> String {
    format!("(extract(epoch from {column}) * 1000)::int8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_go_to_hex_and_back() {
        let bytes: Vec<u8> = (0..32).map(|i| (i * 37) as u8).collect();
        let h = hex(&bytes);
        assert_eq!(h.len(), 64);
        assert_eq!(sha256_from_hex(&h).unwrap().to_vec(), bytes);
        assert_eq!(sha256_from_hex(&h.to_uppercase()).unwrap().to_vec(), bytes);
    }

    #[test]
    fn a_hash_of_the_wrong_length_or_letters_is_refused() {
        assert!(sha256_from_hex("abc").is_none());
        assert!(sha256_from_hex(&"g".repeat(64)).is_none());
    }
}
