-- Set when the user deletes the PR's Review: auto-review never queues it again (a manual Run still can).
ALTER TABLE prs ADD COLUMN review_deleted INTEGER NOT NULL DEFAULT 0;
