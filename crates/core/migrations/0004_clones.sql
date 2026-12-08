-- The user's own clone of the repo, once they confirm a proposed link. NULL = the repo
-- uses its cache clone, whose path follows from its name.
ALTER TABLE repos ADD COLUMN clone_path TEXT;
