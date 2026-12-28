-- The organisation's sketch entity templates (API 12): curves
-- drawn once and put down in any part's sketch. Each save is a version, kept
-- for good; a sketch keeps its own copy of the version it put down and says
-- which, so nothing here moves a part. Deleting takes a template off the list
-- and keeps its versions: sketches still name them. As the sheet library is
-- (0014).

create table entity_templates (
    id         uuid primary key,
    org_id     uuid not null references orgs (id),
    -- the latest version's, as a list shows and a name is held once
    name       text not null,
    revision   integer not null,
    deleted_at timestamptz,
    created_by uuid references users (id),
    created_at timestamptz not null default now()
);
create index entity_templates_org on entity_templates (org_id);
-- one name once among those not deleted, whatever its case
create unique index entity_templates_name on entity_templates (org_id, lower(name))
    where deleted_at is null;

create table entity_template_revisions (
    entry_id uuid not null references entity_templates (id),
    revision integer not null,
    -- pdm_protocol::EntityTemplateBody
    body     jsonb not null,
    by_user  uuid references users (id),
    at       timestamptz not null default now(),
    primary key (entry_id, revision)
);
create trigger entity_template_revisions_write_once
    before update or delete on entity_template_revisions
    for each statement execute function pdm_write_once();
create trigger entity_template_revisions_no_truncate
    before truncate on entity_template_revisions
    for each statement execute function pdm_write_once();
