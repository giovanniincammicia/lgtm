-- One PR-comment draft per scope (a single Finding, or the whole Review), so switching
-- scope keeps both. SQLite can't change a UNIQUE constraint in place: rebuild the table.
CREATE TABLE post_drafts_new (
    id                INTEGER PRIMARY KEY,
    review_id         INTEGER NOT NULL REFERENCES reviews (id) ON DELETE CASCADE,
    -- what it posts: 'review' (a GitHub review with inline comments) or 'pr_comment'
    kind              TEXT NOT NULL DEFAULT 'review',
    -- a 'pr_comment' draft's Finding id when it covers one Finding; '' otherwise
    scope             TEXT NOT NULL DEFAULT '',
    -- COMMENT, APPROVE or REQUEST_CHANGES; NULL until the user picks one (the preset applies)
    verdict           TEXT,
    body              TEXT NOT NULL DEFAULT '',
    -- the user's changes to the checklist (JSON): {"<finding id>": {"text": ..., "ticked": ...}}
    comments          TEXT NOT NULL DEFAULT '{}',
    -- a pending review this draft created on GitHub and has not submitted
    pending_review_id TEXT,
    UNIQUE (review_id, kind, scope)
) STRICT;

INSERT INTO post_drafts_new (id, review_id, kind, scope, verdict, body, comments, pending_review_id)
SELECT id, review_id, kind,
       CASE WHEN kind = 'pr_comment' THEN COALESCE(CAST(json_extract(comments, '$.finding') AS TEXT), '') ELSE '' END,
       verdict, body, comments, pending_review_id
FROM post_drafts;

DROP TABLE post_drafts;
ALTER TABLE post_drafts_new RENAME TO post_drafts;
