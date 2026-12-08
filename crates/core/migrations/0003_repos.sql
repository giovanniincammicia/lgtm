CREATE TABLE repos (
    id          INTEGER PRIMARY KEY,
    -- owner/name as GitHub spells it
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    -- NULL = "No project". Deleting a Project never deletes its repos (or their Reviews).
    project_id  INTEGER REFERENCES projects (id) ON DELETE SET NULL,
    auto_review INTEGER NOT NULL DEFAULT 1,
    -- RFC 3339, UTC; PRs from before this are never auto-reviewed
    first_seen  TEXT NOT NULL
) STRICT;
