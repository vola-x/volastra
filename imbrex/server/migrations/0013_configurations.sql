-- Configurations (API version 4).
--
-- A release that holds a part with more than one configuration bakes each
-- one's geometry before it is made: approved (or needing no approval) it is
-- `baking`, a `geometry` output waiting for each configuration, and only
-- when every one is done is it `released`; one that does not build ends it
-- `not_released`, what it held Draft again. Outputs are per configuration:
-- an item with several has a STEP, a thumbnail and a picture of each.

alter table releases drop constraint if exists releases_state_check;
alter table releases add constraint releases_state_check
    check (state in ('in_review', 'baking', 'released', 'rejected', 'not_released'));

-- a release changes by its decisions alone: in review to baking, released or
-- rejected; baking to released or not released
create or replace function pdm_release_decided() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or not ((old.state, new.state) in (
            ('in_review', 'baking'), ('in_review', 'released'), ('in_review', 'rejected'),
            ('baking', 'released'), ('baking', 'not_released')))
       or new.id <> old.id or new.project_id <> old.project_id
       or new.level <> old.level or new.message <> old.message
       or new.approvers_needed <> old.approvers_needed
       or new.submitted_by <> old.submitted_by or new.submitted_at <> old.submitted_at
       or new.submitted_device is distinct from old.submitted_device then
        raise exception 'pdm: a release is write-once but for its decisions'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    return new;
end
$$;

-- an output is of one configuration of its item, or of the item whole
alter table outputs add column configuration bigint;
alter table outputs add column configuration_name text;
alter table outputs drop constraint if exists outputs_kind_check;
alter table outputs add constraint outputs_kind_check
    check (kind in ('step', 'pdf', 'dxf', 'thumbnail', 'picture', 'geometry'));
alter table outputs drop constraint if exists outputs_release_id_version_id_kind_key;
create unique index outputs_one on outputs
    (release_id, version_id, kind, coalesce(configuration, -1));

create or replace function pdm_output_forward() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or new.id <> old.id or new.release_id <> old.release_id
       or new.item_id <> old.item_id or new.version_id <> old.version_id
       or new.kind <> old.kind
       or new.configuration is distinct from old.configuration
       or new.configuration_name is distinct from old.configuration_name then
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

-- an item in a release that is baking is in no other, as one in review
create or replace function pdm_item_current(ids uuid[]) returns void language plpgsql as $$
begin
    perform 1 from items i join (select distinct id from unnest(ids) as want (id)) want
                                 on want.id = i.id
      order by i.id for no key update of i;
    delete from item_current ic using unnest(ids) as want (id) where ic.item_id = want.id;
    insert into item_current (item_id, latest_id, latest_at,
                              rev_level, rev_label, rev_version, rev_release, rev_at,
                              rev_obsolete, main_label, main_version, main_release, main_at,
                              main_obsolete, in_review, shown_id, title, part_number, properties)
    select i.id, lv.id, lv.created_at,
           rv.level, rv.label, rv.version_id, rv.release_id, rv.at,
           exists (select 1 from obsoletions o
                    where o.item_id = rv.item_id and o.level = rv.level
                      and o.label = rv.label),
           mr.label, mr.version_id, mr.release_id, mr.at,
           exists (select 1 from obsoletions o
                    where o.item_id = mr.item_id and o.level = 'production'
                      and o.label = mr.label),
           exists (select 1 from release_lines rl join releases rr on rr.id = rl.release_id
                    where rl.item_id = i.id and rr.state in ('in_review', 'baking')),
           v.id, v.title, v.part_number, v.properties
      from (select distinct id from unnest(ids) as want (id)) want
      join items i on i.id = want.id
      join lateral (select id, created_at from versions lv
                     where lv.item_id = i.id
                       and not exists (select 1 from branches db
                                        where db.id = lv.branch_id
                                          and db.deleted_at is not null)
                     order by lv.number desc limit 1) lv on true
      left join lateral (select * from revisions r where r.item_id = i.id
                          order by r.level = 'production' desc, r.at desc limit 1) rv on true
      left join lateral (select * from revisions r
                          where r.item_id = i.id and r.level = 'production'
                          order by r.at desc limit 1) mr on true
      join versions v on v.id = coalesce(mr.version_id, lv.id);
end
$$;
