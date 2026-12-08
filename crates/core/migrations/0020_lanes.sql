-- Lanes replace the per-repo triage-labels lookup: its cache goes, and a Project may
-- override the global Lane list (JSON array of labels; NULL = use the global list).
ALTER TABLE repos DROP COLUMN triage_labels;
ALTER TABLE projects ADD COLUMN lanes TEXT;
