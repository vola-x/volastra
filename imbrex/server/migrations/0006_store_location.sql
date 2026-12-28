-- Where an org's store is, as its admin wrote it: what
-- `hello` says before signing in and Settings fills the store with. ''
-- when never said.
alter table orgs add column store_location text not null default '';
