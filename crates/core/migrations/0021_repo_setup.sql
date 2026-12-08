-- Repos whose Repo setup is done or skipped: it is asked once per repo. Repos tracked before
-- this migration count as set up, and keep their auto-review value.
CREATE TABLE repos_set_up (
    name TEXT PRIMARY KEY COLLATE NOCASE
) STRICT;
INSERT INTO repos_set_up (name) SELECT name FROM repos;
