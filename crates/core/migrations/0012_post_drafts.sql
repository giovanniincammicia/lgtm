-- What the user is about to post: kept until it is posted, deleted with its Review.
CREATE TABLE post_drafts (
    id                INTEGER PRIMARY KEY,
    review_id         INTEGER NOT NULL REFERENCES reviews (id) ON DELETE CASCADE,
    -- what it posts: 'review' (a GitHub review with inline comments)
    kind              TEXT NOT NULL DEFAULT 'review',
    -- COMMENT, APPROVE or REQUEST_CHANGES; NULL until the user picks one (the preset applies)
    verdict           TEXT,
    body              TEXT NOT NULL DEFAULT '',
    -- the user's changes to the checklist (JSON): {"<finding id>": {"text": ..., "ticked": ...}}
    comments          TEXT NOT NULL DEFAULT '{}',
    -- a pending review this draft created on GitHub and has not submitted
    pending_review_id TEXT,
    UNIQUE (review_id, kind)
) STRICT;
