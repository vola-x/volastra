-- Each item as a list shows it, kept rather than worked out at every read
-- (the performance review of 2026-10-24): its latest
-- version on a live branch, its revision at the highest level (`rev_`),
-- main (`main_`, its latest Production release, obsolete or not), whether
-- a release of it is in review, and the version it is titled by (main's,
-- else the latest). A list, the search and an item's page read one row
-- per item here instead of three laterals and three lookups each.
--
-- It is the database's own: the triggers below keep it on every write that
-- changes what it holds (a version committed, a branch deleted, a release
-- submitted or decided, a revision made, one made obsolete), in the same
-- transaction, so it is never behind what the tables say. Nothing else
-- writes it. A bulk insert refreshes once per statement.

create table item_current (
    item_id       uuid primary key references items (id),
    latest_id     uuid not null,
    latest_at     timestamptz not null,
    rev_level     text,
    rev_label     text,
    rev_version   uuid,
    rev_release   uuid,
    rev_at        timestamptz,
    rev_obsolete  boolean not null,
    main_label    text,
    main_version  uuid,
    main_release  uuid,
    main_at       timestamptz,
    main_obsolete boolean not null,
    in_review     boolean not null,
    shown_id      uuid not null,
    title         text not null,
    part_number   text,
    properties    jsonb not null
);
create index item_current_title on item_current using gin (title gin_trgm_ops);
create index item_current_part_number on item_current using gin (part_number gin_trgm_ops);

-- 0007 dropped the (item_id, name) key, leaving only a partial index the
-- lock lookups cannot use
create index branches_item on branches (item_id);

-- the rows of `ids` worked out again from the tables. Two transactions
-- changing one item (a commit and a release) take turns on its row in
-- `items`, in id order as approving a release does, so the second works
-- it out again once the first has committed and sees both (each statement
-- of a function reads afresh in read committed); otherwise the last to
-- commit would leave out what the other wrote.
create function pdm_item_current(ids uuid[]) returns void language plpgsql as $$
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
                    where rl.item_id = i.id and rr.state = 'in_review'),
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

-- inserts: once per statement, for the items its rows name
create function pdm_item_current_inserted() returns trigger language plpgsql as $$
begin
    perform pdm_item_current(array(select distinct item_id from inserted));
    return null;
end
$$;

create trigger versions_current after insert on versions
    referencing new table as inserted
    for each statement execute function pdm_item_current_inserted();
create trigger revisions_current after insert on revisions
    referencing new table as inserted
    for each statement execute function pdm_item_current_inserted();
create trigger obsoletions_current after insert on obsoletions
    referencing new table as inserted
    for each statement execute function pdm_item_current_inserted();
create trigger release_lines_current after insert on release_lines
    referencing new table as inserted
    for each statement execute function pdm_item_current_inserted();

-- a branch deleted: its versions are no longer the latest
create function pdm_item_current_branch() returns trigger language plpgsql as $$
begin
    perform pdm_item_current(array[new.item_id]);
    return null;
end
$$;

create trigger branches_current after update of deleted_at on branches
    for each row when (old.deleted_at is distinct from new.deleted_at)
    execute function pdm_item_current_branch();

-- a release decided: its items are no longer in review
create function pdm_item_current_release() returns trigger language plpgsql as $$
begin
    perform pdm_item_current(
        array(select rl.item_id from release_lines rl where rl.release_id = new.id));
    return null;
end
$$;

create trigger releases_current after update of state on releases
    for each row when (old.state is distinct from new.state)
    execute function pdm_item_current_release();

select pdm_item_current(array(select id from items));
