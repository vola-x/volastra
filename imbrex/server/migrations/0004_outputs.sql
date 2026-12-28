-- A release's outputs (ADR-0016 decision 11): STEP, PDF and thumbnails,
-- made on the computer that submitted the release once it is final, each
-- attached once. Any computer may make one still missing.
--
-- An output's state only moves forward (pending, making, uploading, done;
-- failed, and back to pending to try again); done is final, and its file
-- (name, hash, size) is written once (pdm_output_forward).

alter table releases add column submitted_device uuid references devices (id);

create table outputs (
    id         uuid primary key,
    release_id uuid not null references releases (id),
    item_id    uuid not null references items (id),
    version_id uuid not null references versions (id),
    kind       text not null check (kind in ('step', 'pdf', 'thumbnail')),
    state      text not null default 'pending'
               check (state in ('pending', 'making', 'uploading', 'done', 'failed')),
    -- the computer making it
    device_id  uuid references devices (id),
    error      text,
    -- the file beside the version's item.FCStd
    name       text,
    sha256     bytea,
    size       bigint,
    updated_at timestamptz not null default now(),
    unique (release_id, version_id, kind)
);
create index outputs_release on outputs (release_id);
create index outputs_open on outputs (state) where state <> 'done';

create function pdm_output_forward() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or new.id <> old.id or new.release_id <> old.release_id
       or new.item_id <> old.item_id or new.version_id <> old.version_id
       or new.kind <> old.kind then
        raise exception 'pdm: an output is write-once: the release''s, for good'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    if old.state = 'done'
       or not ((old.state, new.state) in (
            ('pending', 'making'), ('pending', 'failed'),
            ('making', 'making'), ('making', 'uploading'), ('making', 'failed'),
            ('uploading', 'done'), ('uploading', 'failed'), ('uploading', 'making'),
            ('failed', 'pending'))) then
        raise exception 'pdm: an output is write-once but for moving forward (% to %)', old.state, new.state
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    if new.state = 'done' and (new.name is null or new.sha256 is null or new.size is null) then
        raise exception 'pdm: an output is write-once: a done one has its file'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    if old.sha256 is not null and (new.sha256 is distinct from old.sha256
       or new.name is distinct from old.name or new.size is distinct from old.size) then
        raise exception 'pdm: an output is write-once: its file is written once'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    return new;
end
$$;

create trigger outputs_forward before update or delete on outputs
    for each row execute function pdm_output_forward();
create trigger outputs_write_once_truncate before truncate on outputs
    for each statement execute function pdm_write_once();

-- once decided, the computer that makes its outputs is the one that
-- submitted it, for good: the decision does not re-point it
create or replace function pdm_release_decided() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or old.state <> 'in_review' or new.state = 'in_review'
       or new.id <> old.id or new.project_id <> old.project_id
       or new.level <> old.level or new.message <> old.message
       or new.approvers_needed <> old.approvers_needed
       or new.submitted_by <> old.submitted_by or new.submitted_at <> old.submitted_at
       or new.submitted_device is distinct from old.submitted_device then
        raise exception 'pdm: a release is write-once but for its one decision'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    return new;
end
$$;
