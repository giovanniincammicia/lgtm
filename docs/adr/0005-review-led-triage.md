# The Review's verdict leads triage

The Inbox card and the first view of a PR lead with the Review's verdict, so "which PR next?" and "what matters in this PR?" are answered without hovering or scanning. We prototyped it before building it, and these decisions came out of that:

- **The card shows the Impact and the must-fix count only.** Impact reads "High / Medium / Low impact" (more familiar than "Wide / Moderate / Narrow", though the GLOSSARY's "blast radius" is closer to the latter). No should-fix count: the must-fix badge stays the one focal point, and the card foot stays on one line.
- **To review stays in recency order.** Ordering by Impact was rejected: cards would jump whenever a Review lands, and PRs with no Review would sink to the bottom.
- **No confidence floor.** Every Finding is shown and postable, whatever its confidence; the reviewer decides what to ignore. The confidence stays visible on the Finding card and in the posted comment. This removed the confidence-floor setting, the "show all" switch and the floor filter in posting.
- **After a failed re-run, the earlier complete Review stays shown**, with a closable notice in the workspace saying how the latest Run ended. The Inbox card doesn't change. Replacing a good verdict with a partial one would make the card less useful exactly when something went wrong.
- **Nothing on the card may make an unreviewed PR look broken.** No Review means no verdict line, not a warning.

How it looks (colours, the must-fix badge, the CI-failing chip, the rail counts, Amber Ink, the focus ring) is in DESIGN.md.
