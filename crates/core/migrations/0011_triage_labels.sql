-- The repo's triage label strings (JSON array in role order) as read from its
-- docs/agents/triage-labels.md; JSON null = the repo has no such file. NULL = not read yet.
ALTER TABLE repos ADD COLUMN triage_labels TEXT;
