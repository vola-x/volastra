-- Merges (API 24): a version made by merging another branch of
-- its item into its own says which version it merged, its second parent. That
-- version's branch may be deleted later; its row stays, as every version's.
alter table versions add column merged_id uuid references versions (id);
