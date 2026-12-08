-- An Issue the user is about to create from one Finding: kept until it is created, deleted
-- with its Finding. NULL title/body: the text made from the Finding.
CREATE TABLE issue_drafts (
    id         INTEGER PRIMARY KEY,
    finding_id INTEGER NOT NULL UNIQUE REFERENCES findings (id) ON DELETE CASCADE,
    title      TEXT,
    body       TEXT
) STRICT;

-- The Issue badge: the Issue created from the Finding (a Finding can be Posted too).
ALTER TABLE findings ADD COLUMN issue_number INTEGER;
ALTER TABLE findings ADD COLUMN issue_id     TEXT;
ALTER TABLE findings ADD COLUMN issue_url    TEXT;
