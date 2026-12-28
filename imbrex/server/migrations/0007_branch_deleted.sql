-- A branch deleted: its row kept, with who deleted it
-- and when, so its history and the audit stay; nothing lists it or its
-- versions after. Versions are write-once and stay too, their files
-- untouched in the store. Its name is free again.
alter table branches
    add column deleted_at timestamptz,
    add column deleted_by uuid references users (id);
alter table branches drop constraint if exists branches_item_id_name_key;
create unique index branches_item_name on branches (item_id, name)
    where deleted_at is null;
