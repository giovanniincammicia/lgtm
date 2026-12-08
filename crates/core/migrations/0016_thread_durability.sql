-- Thread durability: what a relaunched session must know.

-- the worktree head the session was last told about; a later message says when it moved
ALTER TABLE threads ADD COLUMN head_sha TEXT;
-- the current session's running `total_cost_usd` (the CLI reports a session total, kept
-- across --resume), so each turn adds only its own share to cost_estimate_usd
ALTER TABLE threads ADD COLUMN session_cost_usd REAL;

UPDATE threads SET head_sha = start_head_sha;
