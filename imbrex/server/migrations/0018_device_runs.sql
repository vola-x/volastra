-- What each computer runs, as it last connected (ADR-0024 decision 11):
-- its app's version, when that was built, and the server protocols it
-- speaks. Null and empty for an app before that said nothing.
alter table devices
    add column app_version  text,
    add column app_built_at timestamptz,
    add column speaks       integer[] not null default '{}';
