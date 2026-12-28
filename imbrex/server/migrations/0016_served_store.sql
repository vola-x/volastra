-- A store the server serves, an S3 bucket (ADR-0024 decisions 2, 3): files
-- on their way in are staged under staging/<upload>/ until the server
-- copies them into <item>/<version>/ at a commit (or an output done, or a
-- bad file put back). An upload belongs to the computer that asked for it;
-- the item and version it names may not exist yet (a new item's first).
create table uploads (
    id           uuid primary key,
    org_id       uuid not null references orgs (id),
    project_id   uuid not null references projects (id),
    item_id      uuid not null,
    version_id   uuid not null,
    purpose      text not null check (purpose in ('commit', 'output', 'put_back')),
    by_user      uuid not null references users (id),
    device_id    uuid not null references devices (id),
    created_at   timestamptz not null default now(),
    -- copied into place: its staging copies may go
    placed_at    timestamptz
);
create index uploads_version on uploads (version_id);
create index uploads_unplaced on uploads (created_at) where placed_at is null;

create table upload_files (
    upload_id    uuid not null references uploads (id) on delete cascade,
    name         text not null,
    sha256       bytea not null,
    size         bigint not null check (size >= 0),
    -- each piece's hash, where the computer sent them: whoever fetches it
    -- checks each range as it lands
    chunk_size   bigint,
    chunks       jsonb,
    -- S3's own id of a multipart upload; none: one PUT
    multipart_id text,
    part_size    bigint,
    -- every byte is there, at its size
    staged_at    timestamptz,
    primary key (upload_id, name)
);

-- A committed file's pieces, as its upload said them, for store.urls.
create table file_chunks (
    version_id   uuid not null references versions (id),
    name         text not null,
    chunk_size   bigint not null,
    chunks       jsonb not null,
    primary key (version_id, name)
);
