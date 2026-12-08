-- Reviews and what builds them. Every row below cascades from its Review.

-- At most one per PR.
CREATE TABLE reviews (
    id             INTEGER PRIMARY KEY,
    -- GitHub node id
    pr_id          TEXT NOT NULL UNIQUE REFERENCES prs (id) ON DELETE CASCADE,
    -- tour progress (JSON), reset when a Run produces new Sections
    tour           TEXT,
    -- the earlier Run being looked at read-only; NULL = the latest
    viewing_run_id INTEGER REFERENCES runs (id) ON DELETE SET NULL
) STRICT;

-- One generation of a Review.
CREATE TABLE runs (
    id                INTEGER PRIMARY KEY,
    review_id         INTEGER NOT NULL REFERENCES reviews (id) ON DELETE CASCADE,
    state             TEXT NOT NULL CHECK (state IN ('queued', 'running', 'complete', 'incomplete', 'interrupted')),
    -- the alias asked for, and what the CLI resolved it to
    model             TEXT NOT NULL,
    model_id          TEXT,
    effort            TEXT,
    head_sha          TEXT,
    -- the merge base the diff starts from
    base_sha          TEXT,
    -- a stacked PR's parent head (its base branch tip) as this Run saw it
    parent_head_sha   TEXT,
    -- refs/pr-review/<pr>/<run>/{head,base}, which keep this Run's diff rebuildable
    head_ref          TEXT,
    base_ref          TEXT,
    -- RFC 3339, UTC
    queued_at         TEXT NOT NULL,
    started_at        TEXT,
    ended_at          TEXT,
    prompt            TEXT,
    -- 1 when the prompt came from the user's edited template
    prompt_edited     INTEGER NOT NULL DEFAULT 0,
    diagram_version   TEXT,
    -- token counts (JSON), the CLI's list-price estimate, the subscription windows (JSON)
    usage             TEXT,
    cost_estimate_usd REAL,
    rate_limit        TEXT,
    -- why it ended without finalizing, when the app knows
    error             TEXT,
    -- set through set_impact / submit_merge_confidence
    summary           TEXT,
    impact            TEXT CHECK (impact IN ('red', 'amber', 'green')),
    impact_reason     TEXT,
    merge_confidence  INTEGER CHECK (merge_confidence BETWEEN 1 AND 5),
    -- JSON arrays of text
    merge_reasons     TEXT,
    uncovered_files   TEXT
) STRICT;

CREATE INDEX runs_review ON runs (review_id);

-- The coarse progress of a Run: one row per phase or tool call.
CREATE TABLE run_events (
    id     INTEGER PRIMARY KEY,
    run_id INTEGER NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    at     TEXT NOT NULL,
    phase  TEXT NOT NULL,
    tool   TEXT,
    error  TEXT
) STRICT;

CREATE TABLE sections (
    id            INTEGER PRIMARY KEY,
    run_id        INTEGER NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    -- the id the agent uses: s1, s2, ... in the order added
    key           TEXT NOT NULL,
    -- explanation order
    position      INTEGER NOT NULL,
    title         TEXT NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('ui', 'logic', 'data_schema', 'api', 'tests', 'config_infra', 'docs', 'dependencies')),
    explanation   TEXT NOT NULL,
    impact        TEXT CHECK (impact IN ('red', 'amber', 'green')),
    impact_reason TEXT,
    -- sanitized diagram HTML, or why there is none
    diagram       TEXT,
    no_diagram    TEXT,
    UNIQUE (run_id, key)
) STRICT;

-- The Run's Change manifest.
CREATE TABLE changes (
    run_id     INTEGER NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    -- the stable Change ID
    id         TEXT NOT NULL,
    -- manifest order
    position   INTEGER NOT NULL,
    file       TEXT NOT NULL,
    old_start  INTEGER NOT NULL,
    new_start  INTEGER NOT NULL,
    additions  INTEGER NOT NULL,
    deletions  INTEGER NOT NULL,
    section_id INTEGER REFERENCES sections (id) ON DELETE SET NULL,
    note       TEXT,
    PRIMARY KEY (run_id, id)
) STRICT;

CREATE TABLE findings (
    id               INTEGER PRIMARY KEY,
    review_id        INTEGER NOT NULL REFERENCES reviews (id) ON DELETE CASCADE,
    -- the Run that found it; NULL for a manual Finding, which Runs never touch
    run_id           INTEGER REFERENCES runs (id) ON DELETE CASCADE,
    kind             TEXT NOT NULL CHECK (kind IN ('problem', 'improvement')),
    -- problems only
    severity         TEXT CHECK (severity IN ('must_fix', 'should_fix')),
    pre_existing     INTEGER NOT NULL DEFAULT 0,
    category         TEXT NOT NULL CHECK (category IN ('correctness', 'security', 'breaking_change', 'error_handling',
                                                       'data_integrity', 'performance', 'tests', 'maintainability')),
    confidence       REAL NOT NULL CHECK (confidence BETWEEN 0 AND 1),
    title            TEXT NOT NULL,
    why              TEXT NOT NULL,
    evidence         TEXT NOT NULL,
    proposed_code    TEXT,
    -- the anchor: a whole file when the lines are NULL; side is 'old' or 'new'
    file             TEXT NOT NULL,
    side             TEXT CHECK (side IN ('old', 'new')),
    start_line       INTEGER,
    end_line         INTEGER,
    -- Finding state, set only by the user
    state            TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'ignored')),
    ignore_reason    TEXT,
    edited           INTEGER NOT NULL DEFAULT 0,
    manual           INTEGER NOT NULL DEFAULT 0,
    edited_via_chat  INTEGER NOT NULL DEFAULT 0,
    -- on a re-run: the earlier Finding this one continues, and how the Run marked it
    prior_finding_id INTEGER REFERENCES findings (id) ON DELETE SET NULL,
    match_result     TEXT CHECK (match_result IN ('resolved', 'still_open')),
    -- the Posted badge: what was posted ('review_comment', 'pr_comment', 'issue'), GitHub's id, URL, commit
    posted_kind      TEXT,
    posted_id        TEXT,
    posted_url       TEXT,
    posted_commit    TEXT
) STRICT;

CREATE INDEX findings_review ON findings (review_id);
CREATE INDEX findings_run ON findings (run_id);
