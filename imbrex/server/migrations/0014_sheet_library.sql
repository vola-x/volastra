-- The organisation's sheet templates: one title block and one set of
-- drawing settings for all its projects, kept once. Each save is a revision, kept for
-- good; a drawing takes a copy of a template's sheets and says which revision,
-- so nothing here moves a drawing. Deleting takes an entry off the list and keeps its
-- revisions: drawings still name them. As the bend tables are (0011).

create table sheet_library (
    id         uuid primary key,
    org_id     uuid not null references orgs (id),
    -- 'template' (pdm_protocol::SheetLibraryKind), never changed
    kind       text not null check (kind in ('template')),
    -- the latest revision's, as a list shows and a name is held once
    name       text not null,
    revision   integer not null,
    deleted_at timestamptz,
    created_by uuid references users (id),
    created_at timestamptz not null default now()
);
create index sheet_library_org on sheet_library (org_id);
-- one name once among those of its kind not deleted, whatever its case
create unique index sheet_library_name on sheet_library (org_id, kind, lower(name))
    where deleted_at is null;

create table sheet_library_revisions (
    entry_id uuid not null references sheet_library (id),
    revision integer not null,
    -- pdm_protocol::SheetLibraryBody
    body     jsonb not null,
    by_user  uuid references users (id),
    at       timestamptz not null default now(),
    primary key (entry_id, revision)
);
create trigger sheet_library_revisions_write_once
    before update or delete on sheet_library_revisions
    for each statement execute function pdm_write_once();
create trigger sheet_library_revisions_no_truncate
    before truncate on sheet_library_revisions
    for each statement execute function pdm_write_once();
