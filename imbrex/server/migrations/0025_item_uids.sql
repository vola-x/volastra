-- One item per document in an organisation (API 19).
--
-- Every document has a uid from the moment it is made, kept by every save
-- but Save As and by every version of its item. An Add says the uid of the
-- document it adds: a second Add of the same document (a copy of the file
-- made in a file browser, or put back from where the first Add moved it) is
-- refused, and an assembly whose part's file went finds the item by it,
-- at the version its file became (`version_id`). Written with the item, in
-- its transaction, and never changed. No rows for items added before: the
-- servers holding any are cleared.

create table item_uids (
    org_id     uuid not null references orgs (id),
    uid        text not null,
    item_id    uuid not null references items (id),
    version_id uuid not null references versions (id),
    primary key (org_id, uid)
);
create index item_uids_item on item_uids (item_id);
