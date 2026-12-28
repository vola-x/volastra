-- Each computer's Imbrex Link version, as it last connected: Volastra,
-- Imbrex Link and Imbrex each have a version of their own (2026-11-21).
-- Null for an app before that said nothing.
alter table devices add column link_version text;
