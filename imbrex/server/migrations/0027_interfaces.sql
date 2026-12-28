-- Copies parts have of other parts' sketches, planes, axes and points
-- (API 22). Apart from `version_refs`: a part opens without
-- the parts its copies are from, so no fetch, bill of materials or walk of
-- what uses what follows them. What each copy is of is in the versions'
-- manifests (`interface_uses`, `offers`).
create table version_interfaces (
    version_id uuid not null references versions (id),
    to_item    uuid not null references items (id),
    to_version uuid not null references versions (id),
    primary key (version_id, to_item, to_version)
);
create index version_interfaces_to_item on version_interfaces (to_item);
create index version_interfaces_to_version on version_interfaces (to_version);

-- a release says which of its parts have copies of which others' items
alter table release_uses drop constraint release_uses_kind_check;
alter table release_uses add constraint release_uses_kind_check
    check (kind in ('component', 'model', 'interface'));

create trigger version_interfaces_write_once before update or delete on version_interfaces
    for each row execute function pdm_write_once();
create trigger version_interfaces_write_once_truncate before truncate on version_interfaces
    for each statement execute function pdm_write_once();
