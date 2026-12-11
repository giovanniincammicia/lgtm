## Agent skills

### Issue tracker

Issues live in GitHub Issues on `giovanniincammicia/lgtm` (via `gh`). See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` + `docs/adr/` at the root. See `docs/agents/domain.md`.

## What you decide without asking
- On branches other than `main`: push, force-push on the PR's own branch, resolve conflicts, open or update the PR. Do it and tell me in one line.
- After a merge: delete the local branch and worktree and close the sub-session, unless there is work not pushed.
- Before starting: fetch and start from the latest version of the right base branch. Check for conflicts before you announce a PR.
- A technical design choice with a clear recommended option that can be undone: take it and explain it in one line.
