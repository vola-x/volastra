-- The lifecycle (ADR-0016 decisions 5 and 6): settings, releases, their
-- approvals, the revisions they make, and revisions made obsolete.
--
-- What is decided stays decided, whatever the code above asks: a release's
-- lines, what they use, approvals, revisions and obsoletions are write-once;
-- a release itself changes once, from in review to released or rejected
-- (pdm_release_decided).

-- the mockups' roles: an approver approves; an editor releases where no
-- approval is asked
alter table memberships drop constraint memberships_role_check;
update memberships set role = 'approver' where role = 'releaser';
alter table memberships add constraint memberships_role_check
    check (role in ('viewer', 'editor', 'approver', 'admin'));

-- an org's settings (project none) or a project's overrides, as JSON
-- (pdm-protocol's Lifecycle and Overrides)
create table lifecycle_settings (
    org_id     uuid not null references orgs (id),
    project_id uuid references projects (id),
    settings   jsonb not null,
    updated_by uuid not null references users (id),
    updated_at timestamptz not null default now()
);
create unique index lifecycle_settings_org on lifecycle_settings (org_id)
    where project_id is null;
create unique index lifecycle_settings_project on lifecycle_settings (project_id)
    where project_id is not null;

create table releases (
    id               uuid primary key,
    project_id       uuid not null references projects (id),
    level            text not null check (level in ('prototype', 'production')),
    state            text not null check (state in ('in_review', 'released', 'rejected')),
    message          text not null default '',
    approvers_needed integer not null check (approvers_needed >= 0),
    submitted_by     uuid not null references users (id),
    submitted_at     timestamptz not null default now(),
    decided_at       timestamptz,
    rejected_by      uuid references users (id),
    comment          text
);
create index releases_project on releases (project_id, submitted_at desc);

-- each item a release holds, at its exact version, and its revision (a line
-- that stays keeps the one it has)
create table release_lines (
    release_id uuid not null references releases (id),
    item_id    uuid not null references items (id),
    version_id uuid not null references versions (id),
    revision   text not null,
    stays      boolean not null,
    primary key (release_id, item_id)
);
create index release_lines_item on release_lines (item_id);

-- what each line uses, frozen at the exact version
create table release_uses (
    release_id    uuid not null references releases (id),
    item_id       uuid not null references items (id),
    uses_item     uuid not null references items (id),
    uses_version  uuid not null references versions (id),
    kind          text not null check (kind in ('component', 'model')),
    count         integer not null check (count > 0),
    primary key (release_id, item_id, uses_item, kind)
);

create table approvals (
    release_id uuid not null references releases (id),
    user_id    uuid not null references users (id),
    at         timestamptz not null default now(),
    primary key (release_id, user_id)
);

create table revisions (
    item_id    uuid not null references items (id),
    level      text not null check (level in ('prototype', 'production')),
    label      text not null,
    version_id uuid not null references versions (id),
    release_id uuid not null references releases (id),
    at         timestamptz not null default now(),
    primary key (item_id, level, label)
);
create index revisions_version on revisions (version_id);
create index revisions_item_at on revisions (item_id, at);

create table obsoletions (
    item_id uuid not null,
    level   text not null,
    label   text not null,
    by_user uuid not null references users (id),
    at      timestamptz not null default now(),
    reason  text not null default '',
    primary key (item_id, level, label),
    foreign key (item_id, level, label) references revisions (item_id, level, label)
);

create function pdm_release_decided() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or old.state <> 'in_review' or new.state = 'in_review'
       or new.id <> old.id or new.project_id <> old.project_id
       or new.level <> old.level or new.message <> old.message
       or new.approvers_needed <> old.approvers_needed
       or new.submitted_by <> old.submitted_by or new.submitted_at <> old.submitted_at then
        raise exception 'pdm: a release is write-once but for its one decision'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    return new;
end
$$;

create trigger releases_decided before update or delete on releases
    for each row execute function pdm_release_decided();
create trigger releases_write_once_truncate before truncate on releases
    for each statement execute function pdm_write_once();

create trigger release_lines_write_once before update or delete on release_lines
    for each row execute function pdm_write_once();
create trigger release_lines_write_once_truncate before truncate on release_lines
    for each statement execute function pdm_write_once();
create trigger release_uses_write_once before update or delete on release_uses
    for each row execute function pdm_write_once();
create trigger release_uses_write_once_truncate before truncate on release_uses
    for each statement execute function pdm_write_once();
create trigger approvals_write_once before update or delete on approvals
    for each row execute function pdm_write_once();
create trigger approvals_write_once_truncate before truncate on approvals
    for each statement execute function pdm_write_once();
create trigger revisions_write_once before update or delete on revisions
    for each row execute function pdm_write_once();
create trigger revisions_write_once_truncate before truncate on revisions
    for each statement execute function pdm_write_once();
create trigger obsoletions_write_once before update or delete on obsoletions
    for each row execute function pdm_write_once();
create trigger obsoletions_write_once_truncate before truncate on obsoletions
    for each statement execute function pdm_write_once();
