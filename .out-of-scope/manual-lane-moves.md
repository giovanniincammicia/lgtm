# Moving cards between board lanes by hand

lgtm does not let you move a card from one lane to another on the Issues or Inbox boards: no drag-and-drop, no "Move to" action.

## Why this is out of scope

A lane is a view of state that lives on GitHub. On the Issues board, the lane comes from the Issue's triage label, mapped through the repo's `docs/agents/triage-labels.md`. On the Inbox, it comes from the PR's review state. The board only reads that state and places each card where it belongs (`ISSUE_LANES` in `src/board.ts`).

Moving a card by hand would turn the board into a second place to change that state, and lgtm into a label writer. That would need decisions with no clean answer: which label a drop into Ready sets (agent or human), what "back to Triage" removes, undo and failure handling for a write to GitHub, and per-repo label mappings. It also bypasses the real triage step, which runs as a session from the card's Triage action and decides the label with reasons.

So the status changes where it's decided (triage, GitHub), and the card moves on its own: the boards reload on open, on window focus and on Refresh.

## Prior requests

- #50: "Drag Issue cards between lanes to relabel them"
