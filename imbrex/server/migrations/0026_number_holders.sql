-- Who holds a part number, found by index. A version
-- holds its numbers while it is the newest of a live branch of its own, a
-- revision released it, or it is a line of a release not yet decided
-- (`ops/part_numbers.rs`, `holders`): each read by the version, on every
-- Add, commit and release, so each wants an index on it (`revisions`
-- has `revisions_version`).
create index branches_head on branches (head_id) where deleted_at is null;
create index release_lines_version on release_lines (version_id);
