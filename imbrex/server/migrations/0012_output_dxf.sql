-- A drawing's DXF: its sheets as CAD, a release
-- output beside its PDF, made with it from the version the release holds.
alter table outputs drop constraint if exists outputs_kind_check;
alter table outputs add constraint outputs_kind_check
    check (kind in ('step', 'pdf', 'dxf', 'thumbnail', 'picture'));
