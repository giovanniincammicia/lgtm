-- The Run queue: manual Runs go ahead of automatic ones, oldest first within each.
ALTER TABLE runs ADD COLUMN manual INTEGER NOT NULL DEFAULT 0;

CREATE INDEX runs_queue ON runs (state, manual, id);
