-- A part number belongs to one item in an organisation (API 16).
--
-- Each part number a version gives, a row each: each configuration's (what
-- it shows, else its own, else the item's), each body's in each
-- configuration, and each set of an algorithmic part an assembly uses, which
-- the algorithmic part holds (`item_id`), not the assembly whose version gives
-- it (`version_id`). Written with the version, in its transaction, and never
-- changed, as the version is not. Two are the same number trimmed and
-- whatever their case (`key`), in one organisation (`org_id`).
--
-- Whether a row holds its number is its version's standing, read when asked:
-- the version its item is shown as (`item_current.shown_id`: main's, else its
-- newest), a version a revision released, or a line of a release not yet
-- decided. No rows for versions
-- committed before: the servers holding any were cleared.

create table part_numbers (
    version_id    uuid not null references versions (id),
    item_id       uuid not null references items (id),
    org_id        uuid not null references orgs (id),
    key           text not null,
    number        text not null,
    configuration text,
    body          text
);
create index part_numbers_key on part_numbers (org_id, key);
create index part_numbers_version on part_numbers (version_id);
