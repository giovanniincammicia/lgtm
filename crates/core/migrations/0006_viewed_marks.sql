-- Files the user marked viewed in a PR's diff, at the head they saw. Marks made on another
-- head are cleared, so a push starts the PR unviewed again.
CREATE TABLE viewed_marks (
    pr_id TEXT NOT NULL REFERENCES prs (id) ON DELETE CASCADE,
    file  TEXT NOT NULL,
    -- full commit SHA
    head  TEXT NOT NULL,
    PRIMARY KEY (pr_id, file)
) STRICT;
