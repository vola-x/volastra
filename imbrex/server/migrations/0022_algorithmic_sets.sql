-- Algorithmic parts (API 15).
--
-- An algorithmic part is a part its script makes from arguments: a release of
-- it locks the script and bakes nothing. A release holding an assembly that
-- uses sets of its arguments bakes each set before it is made, as a
-- configuration is (0013): a `geometry` output of the part's version for each
-- set, named by its key, which whatever uses that set reads and runs no script.
-- The set is kept with its output, whole (key, values, label, part number), so
-- the computer making it needs nothing else.

alter table outputs add column algo_set jsonb;

-- one output of a kind per configuration and per set
drop index if exists outputs_one;
create unique index outputs_one on outputs
    (release_id, version_id, kind, coalesce(configuration, -1),
     coalesce(algo_set ->> 'key', ''));

create or replace function pdm_output_forward() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or new.id <> old.id or new.release_id <> old.release_id
       or new.item_id <> old.item_id or new.version_id <> old.version_id
       or new.kind <> old.kind
       or new.configuration is distinct from old.configuration
       or new.configuration_name is distinct from old.configuration_name
       or new.algo_set is distinct from old.algo_set then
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
