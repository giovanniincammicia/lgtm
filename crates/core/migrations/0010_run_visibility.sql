-- What a Run shows while and after it works.

-- the model's name as the CLI described it (e.g. "Opus 5.5"), for the Review's label
ALTER TABLE runs ADD COLUMN model_name TEXT;

-- what a progress row is about: a Section's title, a file read, a warning
ALTER TABLE run_events ADD COLUMN detail TEXT;
