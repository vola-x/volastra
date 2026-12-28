-- An item's own message in a release, beside the release's: empty, the release's message applies to it.
alter table release_lines add column message text not null default '';
