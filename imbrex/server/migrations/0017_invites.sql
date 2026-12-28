-- Invitations (ADR-0024 decision 12): an account made with no password
-- yet ('' never verifies), and the one-time code its person joins with,
-- choosing one. Only the code's SHA-256 is kept. Joining deletes the row;
-- an account with one has never signed in.
create table invites (
    user_id     uuid primary key references users (id) on delete cascade,
    code_sha256 bytea not null unique,
    made_by     uuid not null references users (id),
    made_at     timestamptz not null default now(),
    expires_at  timestamptz not null
);
