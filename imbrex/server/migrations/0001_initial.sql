-- the PDM's first schema (ADR-0016, ADR-0018).
--
-- Every row carries its org (directly or through what it belongs to), so a
-- hosted server can keep many orgs in one database. What is checked in is
-- never changed: versions, their references and the audit log refuse UPDATE,
-- DELETE and TRUNCATE (pdm_write_once), whatever the code above asks.

create extension if not exists pg_trgm;

create function pdm_write_once() returns trigger language plpgsql as $$
begin
    raise exception 'pdm: % is write-once', tg_table_name
        using errcode = 'P0001', hint = 'pdm_write_once';
end
$$;

create table orgs (
    id         uuid primary key,
    name       text not null,
    store_id   uuid not null unique,
    created_at timestamptz not null default now()
);

create table users (
    id            uuid primary key,
    org_id        uuid not null references orgs (id),
    email         text not null,
    name          text not null,
    password_hash text not null,
    admin         boolean not null default false,
    disabled      boolean not null default false,
    created_at    timestamptz not null default now()
);
create unique index users_email on users (lower(email));

-- One signed-in computer each. Only the token's SHA-256 is kept.
create table devices (
    id           uuid primary key,
    user_id      uuid not null references users (id),
    name         text not null,
    token_sha256 bytea not null unique,
    created_at   timestamptz not null default now(),
    last_seen_at timestamptz not null default now(),
    revoked_at   timestamptz
);
create index devices_user on devices (user_id);

create table projects (
    id         uuid primary key,
    org_id     uuid not null references orgs (id),
    name       text not null,
    created_at timestamptz not null default now(),
    unique (org_id, name)
);

create table memberships (
    project_id uuid not null references projects (id),
    user_id    uuid not null references users (id),
    role       text not null check (role in ('viewer', 'editor', 'releaser', 'admin')),
    primary key (project_id, user_id)
);

create table items (
    id         uuid primary key,
    project_id uuid not null references projects (id),
    kind       text not null check (kind in ('part', 'assembly', 'drawing')),
    created_by uuid not null references users (id),
    created_at timestamptz not null default now()
);
create index items_project on items (project_id);

-- A branch's head moves on with each check-in; the versions it points at
-- never change. A branch is made with its head (a new item's main gets it in
-- the same transaction).
create table branches (
    id           uuid primary key,
    item_id      uuid not null references items (id),
    name         text not null,
    from_version uuid,
    head_id      uuid,
    created_by   uuid not null references users (id),
    created_at   timestamptz not null default now(),
    unique (item_id, name)
);

create table versions (
    id            uuid primary key,
    item_id       uuid not null references items (id),
    branch_id     uuid not null references branches (id),
    number        integer not null check (number > 0),
    parent_id     uuid references versions (id),
    file_sha256   bytea not null check (length(file_sha256) = 32),
    file_size     bigint not null check (file_size >= 0),
    title         text not null,
    part_number   text,
    properties    jsonb not null default '{}',
    manifest      jsonb not null,
    message       text not null default '',
    copied_from   uuid references versions (id),
    created_by    uuid not null references users (id),
    device_id     uuid references devices (id),
    created_at    timestamptz not null default now(),
    unique (item_id, number)
);
create index versions_branch on versions (branch_id);
create index versions_title on versions using gin (title gin_trgm_ops);
create index versions_part_number on versions using gin (part_number gin_trgm_ops);
create index versions_properties on versions using gin (properties jsonb_path_ops);

alter table branches
    add foreign key (from_version) references versions (id),
    add foreign key (head_id) references versions (id);

-- What each version uses (ADR-0016 decision 7), for where-used and BOMs.
create table version_refs (
    version_id uuid not null references versions (id),
    to_item    uuid not null references items (id),
    to_version uuid not null references versions (id),
    -- followed: a branch's latest commit, or main (the latest Production
    -- release); neither: pinned to to_version
    follows    uuid references branches (id),
    follows_main boolean not null default false
               check (not (follows_main and follows is not null)),
    kind       text not null check (kind in ('component', 'model')),
    count      integer not null check (count > 0),
    primary key (version_id, to_item, kind)
);
create index version_refs_to_item on version_refs (to_item);

-- One editor per branch: taking a lock is one INSERT, which the primary key
-- refuses while it is held. Never broken (ADR-0016 decision 4).
create table locks (
    branch_id uuid primary key references branches (id),
    user_id   uuid not null references users (id),
    device_id uuid not null references devices (id),
    taken_at  timestamptz not null default now()
);

-- Who waits for a branch to be unlocked (`locks.wait`): told, and
-- forgotten, when it is.
create table lock_waits (
    branch_id uuid not null references branches (id),
    user_id   uuid not null references users (id),
    since     timestamptz not null default now(),
    primary key (branch_id, user_id)
);

create table audit (
    id        bigserial primary key,
    org_id    uuid not null references orgs (id),
    at        timestamptz not null default now(),
    user_id   uuid references users (id),
    device_id uuid references devices (id),
    action    text not null,
    subject   uuid,
    detail    jsonb not null default '{}'
);
create index audit_subject on audit (subject);

create trigger versions_write_once before update or delete on versions
    for each row execute function pdm_write_once();
create trigger versions_write_once_truncate before truncate on versions
    for each statement execute function pdm_write_once();
create trigger version_refs_write_once before update or delete on version_refs
    for each row execute function pdm_write_once();
create trigger version_refs_write_once_truncate before truncate on version_refs
    for each statement execute function pdm_write_once();
create trigger audit_write_once before update or delete on audit
    for each row execute function pdm_write_once();
create trigger audit_write_once_truncate before truncate on audit
    for each statement execute function pdm_write_once();
