-- Chat: Threads, what was said in them, and the Proposals they make. Every row cascades
-- from its Review.

CREATE TABLE threads (
    id                INTEGER PRIMARY KEY,
    review_id         INTEGER NOT NULL REFERENCES reviews (id) ON DELETE CASCADE,
    -- what it is about: 'pr', 'finding', 'section', 'change' or 'range'
    item_kind         TEXT NOT NULL CHECK (item_kind IN ('pr', 'finding', 'section', 'change', 'range')),
    -- the item within the Review (a Finding id, a Section key, a Change id, file:lines); NULL for 'pr'
    item_ref          TEXT,
    -- the Run version the item comes from; NULL for 'pr' and Finding Threads (they follow the Finding)
    run_id            INTEGER REFERENCES runs (id) ON DELETE CASCADE,
    -- the CLI session, for --resume; set by the first reply
    session_id        TEXT,
    -- the worktree's head when the session started
    start_head_sha    TEXT,
    -- the alias asked for, what the CLI resolved it to, and the effort
    model             TEXT NOT NULL,
    model_id          TEXT,
    effort            TEXT,
    -- token counts summed over turns (JSON) and the CLI's list-price estimate
    usage             TEXT,
    cost_estimate_usd REAL,
    -- the rendered chat prompt the session started with
    prompt            TEXT,
    created_at        TEXT NOT NULL
) STRICT;

CREATE INDEX threads_review ON threads (review_id);
-- One PR Thread per Review.
CREATE UNIQUE INDEX threads_one_pr ON threads (review_id) WHERE item_kind = 'pr';

CREATE TABLE messages (
    id        INTEGER PRIMARY KEY,
    thread_id INTEGER NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    -- 'user', 'assistant' (text), 'tool' (a tool call: `text` is its name, `input` its JSON
    -- arguments) or 'note' (said by the app, e.g. "Stopped")
    role      TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'tool', 'note')),
    text      TEXT NOT NULL,
    input     TEXT,
    at        TEXT NOT NULL
) STRICT;

CREATE INDEX messages_thread ON messages (thread_id);

CREATE TABLE proposals (
    id         INTEGER PRIMARY KEY,
    thread_id  INTEGER NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    -- 'finding_edit', 'finding' or 'ignore'
    kind       TEXT NOT NULL CHECK (kind IN ('finding_edit', 'finding', 'ignore')),
    -- the Finding it changes; NULL for a new one
    finding_id INTEGER REFERENCES findings (id) ON DELETE CASCADE,
    -- what the agent proposed (JSON)
    payload    TEXT NOT NULL,
    outcome    TEXT NOT NULL DEFAULT 'pending' CHECK (outcome IN ('pending', 'applied', 'discarded')),
    at         TEXT NOT NULL
) STRICT;

CREATE INDEX proposals_thread ON proposals (thread_id);
