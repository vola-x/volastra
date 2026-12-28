-- The organisation's bend tables: K by thickness and bend radius, kept
-- once for all its projects. Each save is a revision, kept for good; a part takes a copy
-- and says which revision, so nothing here moves a part's flat pattern. Deleting takes a
-- table off the list and keeps its revisions: parts still name them.

create table bend_tables (
    id         uuid primary key,
    org_id     uuid not null references orgs (id),
    -- the latest revision's, as a list shows and a name is held once
    name       text not null,
    revision   integer not null,
    deleted_at timestamptz,
    created_by uuid references users (id),
    created_at timestamptz not null default now()
);
create index bend_tables_org on bend_tables (org_id);
-- one name once among those not deleted, whatever its case
create unique index bend_tables_name on bend_tables (org_id, lower(name))
    where deleted_at is null;

create table bend_table_revisions (
    table_id uuid not null references bend_tables (id),
    revision integer not null,
    -- pdm_protocol::BendTableBody
    body     jsonb not null,
    by_user  uuid references users (id),
    at       timestamptz not null default now(),
    primary key (table_id, revision)
);
create trigger bend_table_revisions_write_once
    before update or delete on bend_table_revisions
    for each statement execute function pdm_write_once();
create trigger bend_table_revisions_no_truncate
    before truncate on bend_table_revisions
    for each statement execute function pdm_write_once();
