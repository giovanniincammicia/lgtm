-- The Inbox cache: the last poll's data per PR, kept after a PR leaves the Inbox.
CREATE TABLE prs (
    -- GitHub node id
    id         TEXT PRIMARY KEY NOT NULL,
    -- the github.com login that reached it
    account    TEXT NOT NULL,
    -- the PR as the last poll returned it (JSON)
    data       TEXT NOT NULL,
    -- RFC 3339, UTC
    first_seen TEXT NOT NULL,
    -- 1 when the last poll returned it
    in_inbox   INTEGER NOT NULL DEFAULT 1
) STRICT;
