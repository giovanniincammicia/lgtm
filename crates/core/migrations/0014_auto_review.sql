-- 1 once auto-review has looked at the PR in Needs my review or Mine (non-draft): it gets
-- that one look only, so later polls, pushes (Stale) or a repo switched back on never queue it.
ALTER TABLE prs ADD COLUMN auto_checked INTEGER NOT NULL DEFAULT 0;
