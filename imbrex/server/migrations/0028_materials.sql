-- The organisation's materials and finishes, kept once for all its
-- projects. Each save is a revision, kept for good; a part keeps a copy and says which
-- revision, so nothing here changes what a part weighs. Deleting takes one off the list
-- and keeps its revisions: parts still name them.
--
-- An id is the one the entry has in parts and libraries, and a part may go from one
-- organisation to another: an id is once in an organisation, not once here.

create table materials (
    org_id     uuid not null references orgs (id),
    id         uuid not null,
    -- 'material' or 'finish'
    kind       text not null check (kind in ('material', 'finish')),
    -- the latest revision's, as a list shows and a name is held once
    name       text not null,
    revision   integer not null,
    deleted_at timestamptz,
    created_by uuid references users (id),
    created_at timestamptz not null default now(),
    primary key (org_id, id)
);
-- one name once among a kind's not deleted, whatever its case
create unique index materials_name on materials (org_id, kind, lower(name))
    where deleted_at is null;

create table material_revisions (
    org_id      uuid not null,
    material_id uuid not null,
    revision    integer not null,
    -- pdm_protocol::MaterialBody
    body        jsonb not null,
    by_user     uuid references users (id),
    at          timestamptz not null default now(),
    primary key (org_id, material_id, revision),
    foreign key (org_id, material_id) references materials (org_id, id)
);
create trigger material_revisions_write_once
    before update or delete on material_revisions
    for each statement execute function pdm_write_once();
create trigger material_revisions_no_truncate
    before truncate on material_revisions
    for each statement execute function pdm_write_once();
