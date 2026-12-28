-- The organisation's property templates: named lists of
-- property definitions a model takes as its Template properties, kept once for
-- all its projects, as its bend tables are. Each save is a revision, kept for
-- good; a model takes a copy and says which revision, so nothing here changes
-- a model. Deleting takes a template off the list and keeps its revisions:
-- models still name them.

create table property_templates (
    id         uuid primary key,
    org_id     uuid not null references orgs (id),
    -- the latest revision's, as a list shows and a name is held once
    name       text not null,
    revision   integer not null,
    deleted_at timestamptz,
    created_by uuid references users (id),
    created_at timestamptz not null default now()
);
create index property_templates_org on property_templates (org_id);
-- one name once among those not deleted, whatever its case
create unique index property_templates_name on property_templates (org_id, lower(name))
    where deleted_at is null;

create table property_template_revisions (
    template_id uuid not null references property_templates (id),
    revision    integer not null,
    -- pdm_protocol::PropertyTemplateBody
    body        jsonb not null,
    by_user     uuid references users (id),
    at          timestamptz not null default now(),
    primary key (template_id, revision)
);
create trigger property_template_revisions_write_once
    before update or delete on property_template_revisions
    for each statement execute function pdm_write_once();
create trigger property_template_revisions_no_truncate
    before truncate on property_template_revisions
    for each statement execute function pdm_write_once();
