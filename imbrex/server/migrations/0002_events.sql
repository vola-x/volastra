-- What happened, for the WebSocket's connections (pdm-protocol's
-- events): numbered in the order committed (whoever writes one holds
-- pdm's events lock to its commit, server/src/events.rs), each told to
-- the connections that may see it, and kept so that one that comes back
-- hears what it missed. The audit log stays the record; these may be pruned.

create table events (
    seq        bigserial primary key,
    org_id     uuid not null references orgs (id),
    -- the project it happened in; none for the org's own
    project_id uuid references projects (id),
    -- told only to this user (a computer of theirs signed out)
    only_user  uuid references users (id),
    by_user    uuid references users (id),
    at         timestamptz not null default now(),
    event      jsonb not null
);
create index events_org_seq on events (org_id, seq);
