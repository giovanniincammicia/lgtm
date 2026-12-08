CREATE TABLE projects (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL UNIQUE COLLATE NOCASE,
    -- github.com login; accounts themselves are never stored
    account TEXT NOT NULL
) STRICT;
