-- Who approves a release (API 11): the least role, as
-- its level's approval said when it was submitted (pdm-protocol's
-- Approval::by): approvers and admins, or admins only. Releases made before
-- were approvers'.
alter table releases add column approved_by text not null default 'approver'
    check (approved_by in ('approver', 'admin'));

-- written once with the release, as the rest of what was submitted
create or replace function pdm_release_decided() returns trigger language plpgsql as $$
begin
    if tg_op = 'DELETE'
       or not ((old.state, new.state) in (
            ('in_review', 'baking'), ('in_review', 'released'), ('in_review', 'rejected'),
            ('baking', 'released'), ('baking', 'not_released')))
       or new.id <> old.id or new.project_id <> old.project_id
       or new.level <> old.level or new.message <> old.message
       or new.approvers_needed <> old.approvers_needed
       or new.approved_by <> old.approved_by
       or new.submitted_by <> old.submitted_by or new.submitted_at <> old.submitted_at
       or new.submitted_device is distinct from old.submitted_device then
        raise exception 'pdm: a release is write-once but for its decisions'
            using errcode = 'P0001', hint = 'pdm_write_once';
    end if;
    return new;
end
$$;
