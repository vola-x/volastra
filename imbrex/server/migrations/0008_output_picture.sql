-- A release's large picture: 1024 px square
-- beside the 256 px thumbnail, for every kind of item, made with its other
-- outputs from the versions the release holds.
alter table outputs drop constraint if exists outputs_kind_check;
alter table outputs add constraint outputs_kind_check
    check (kind in ('step', 'pdf', 'thumbnail', 'picture'));
