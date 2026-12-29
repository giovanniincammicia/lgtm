---
name: lgtm
description: A local-first desktop app for reviewing GitHub PRs with AI Reviews.
colors:
  surface: "#ffffff"
  pane: "#f4f5f8"
  raise: "#e9ecf1"
  hover: "#e2e6ec"
  line: "#d9dde4"
  line-strong: "#c6ccd5"
  ink: "#1c2129"
  muted: "#5d6675"
  accent: "#2f6fdb"
  accent-soft: "#e6eefc"
  on-accent: "#ffffff"
  red: "#c93c3c"
  amber: "#b7790f"
  amber-soft: "#fbf1dc"
  amber-ink: "#8f5d00"
  green: "#23885a"
  lane-teal: "#297c9b"
  lane-violet: "#6b55d6"
  lane-plum: "#9a4989"
  surface-dark: "#0f1115"
  pane-dark: "#151820"
  raise-dark: "#1c2029"
  hover-dark: "#232833"
  line-dark: "#2a2f3a"
  line-strong-dark: "#363c49"
  ink-dark: "#d9dde5"
  muted-dark: "#8a92a3"
  accent-dark: "#6aa2ff"
  accent-soft-dark: "#1a2740"
  on-accent-dark: "#000000"
  red-dark: "#ef5d5d"
  amber-dark: "#e8a93a"
  amber-soft-dark: "#2e2512"
  amber-ink-dark: "#e8a93a"
  green-dark: "#4cc38a"
  lane-teal-dark: "#5bb3c5"
  lane-violet-dark: "#8f7cf0"
  lane-plum-dark: "#bf6da7"
typography:
  headline:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: 1.5
  title:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "17px"
    fontWeight: 400
    lineHeight: 1.55
  body:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "14.5px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: 1.5
  overline:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    letterSpacing: "0.05em"
  caption:
    fontFamily: "Atkinson Hyperlegible Next, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
  mono:
    fontFamily: "Atkinson Hyperlegible Mono, ui-monospace, monospace"
    fontSize: "14.5px"
    fontWeight: 400
rounded:
  control: "6px"
  panel: "10px"
  full: "999px"
spacing:
  s1: "4px"
  s2: "8px"
  s3: "12px"
  s4: "16px"
  s5: "24px"
  s6: "32px"
  s7: "48px"
components:
  button:
    backgroundColor: "{colors.raise}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "32px"
    padding: "3px 8px"
  button-hover:
    backgroundColor: "{colors.hover}"
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.on-accent}"
    rounded: "{rounded.control}"
    height: "32px"
  button-danger:
    backgroundColor: "{colors.red}"
    textColor: "{colors.on-accent}"
    rounded: "{rounded.control}"
  input:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    padding: "8px 12px"
  topbar:
    backgroundColor: "{colors.pane}"
    height: "3rem"
  lane:
    backgroundColor: "{colors.pane}"
    rounded: "{rounded.panel}"
    padding: "12px"
  card:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.panel}"
    padding: "12px"
  finding-card:
    backgroundColor: "{colors.raise}"
    rounded: "{rounded.control}"
    padding: "8px 10px"
  chip:
    backgroundColor: "{colors.raise}"
    textColor: "{colors.ink}"
    rounded: "{rounded.full}"
    padding: "0 8px"
  severity-badge:
    textColor: "{colors.on-accent}"
    rounded: "{rounded.control}"
    padding: "1px 5px"
    typography: "{typography.caption}"
  dialog:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.panel}"
    padding: "16px 20px"
---

# Design System: lgtm

## Overview

**Creative North Star: "The Reviewer's Desk"**

A calm, well-lit workbench. The surfaces are quiet cool greys stepped in small tonal moves, everything the reviewer needs sits within reach, and colour appears only where it carries meaning: one blue for action and focus, and a small set of status hues for severity, CI and Impact. The desk recedes so the PR, its Review and its Findings read clearly.

Density is moderate and even: 4px spacing steps, 32px controls, 14.5px body text in a high-legibility face. Light and dark themes follow the OS and are tuned as equals, not one derived from the other. Motion is a 120ms fade at most and drops to zero under reduced motion; the one exception is the Reviewing ring (see Do's and Don'ts).

lgtm rejects three looks outright: a GitHub clone (it is a companion to GitHub, not a copy of it), flashy AI-product styling (no gradients, glows, sparkles or "magic" cues for AI output), and the heavy dashboard (no KPI card grids, decorative stats or big charts).

**Key Characteristics:**
- Tonal layering over shadows; shadows only for things that float.
- One accent colour; status colours mean status and nothing else.
- Legibility first: Atkinson Hyperlegible Next and Mono throughout.
- Quiet resting states, unmistakable focus.
- Light and dark as first-class equals.

## Colors

Cool, low-chroma greys carry the structure; saturated colour is rationed to action and status.

Token names map to the CSS custom properties in `src/styles.css`, which are the source of truth: `surface` → `--bg`, `ink` → `--fg`, `lane-teal` → `--lane-2`, `lane-violet` → `--lane-3`, `lane-plum` → `--lane-4`, the rest by the same name (`--pane`, `--accent`…). `-dark` keys are the values those properties take under `prefers-color-scheme: dark`.

### Primary
- **Review Blue** (accent): primary buttons, focus rings, the resize handle on hover, improvement severity badges. **Blue Wash** (accent-soft) is the background of pressed icon buttons and selected files and filters.

### Secondary
- **Lane colours** (`--lane-1` to `--lane-5`): Review Blue, Lane Teal, Lane Violet, Lane Plum, Slate. On the Issues board they tell one Lane from the next by its place in the Project's list, and start again after five. They mean nothing else.

### Neutral
- **Desk White** (surface): the main canvas, cards on a lane, inputs, dialogs.
- **Pane Grey** (pane): top bar, sidebars, board lanes — the second plane.
- **Raised Grey** (raise): resting buttons, chips, the title row of a Finding card, segmented-tab tracks.
- **Hover Grey** (hover): hover state for neutral buttons and rows.
- **Hairline** (line) and **Strong Hairline** (line-strong): 1px dividers, card and input borders; the strong one for inputs in Settings and dialogs.
- **Ink** (ink): body text. **Slate** (muted): metadata, secondary labels, inactive nav and tabs.

### Status
- **Signal Red** (red): failing CI, must-fix severity, danger actions, red Impact.
- **Caution Amber** (amber) with **Amber Wash** (amber-soft): Stale state, should-fix severity, amber Impact. Amber is for fills, stripes and squares only; amber **text** uses **Amber Ink** (amber-ink, `#8f5d00`: 5.6:1 on Desk White, 4.75:1 on Raised Grey; the same as Caution Amber in dark mode), because Caution Amber text is only 3.65:1 on white. A chip with **text on amber** (Size chip, should-fix badge) is filled with Amber Ink too: white on Caution Amber is 3.65:1, on Amber Ink 5.6:1; in dark mode the fill is the same amber, with black text.
- **Pass Green** (green): passing CI, green Impact, the check on a Fixed Finding.

Dark-mode counterparts carry the `-dark` suffix and are brighter, lower-contrast variants of the same roles; text on accent and on severity chips flips to black in dark mode.

### Named Rules
**The One Accent Rule.** Blue is the only colour that means "act here" or "you are here". Never introduce a second action colour. Two exceptions: the first Lane of the Issues board, where blue is only a Lane colour, and the pupil of the logo.

**The Status Means Status Rule.** Red, amber and green are reserved for severity, CI, Impact and Stale. Never use them for decoration, category coding or emphasis.

## Typography

**Body Font:** Atkinson Hyperlegible Next (with system-ui, sans-serif)
**Label/Mono Font:** Atkinson Hyperlegible Mono (with ui-monospace, monospace)

**Character:** A pairing chosen for legibility over long reading, not for voice. Distinct letterforms (Il1, O0) matter when reading code, repo names and PR numbers all day.

### Hierarchy
- **Headline** (700, 22px, 1.5): PR workspace, chat and Settings page titles.
- **Title** (400, 17px, 1.55): Section explanations and other long-form Review prose — the text a reviewer actually reads.
- **Body** (400, 14.5px, 1.5): default UI text, Finding cards, lists.
- **Label** (600, 13px): lane headings, Finding titles at small size, emphasised metadata.
- **Overline** (400, 13px, 0.05em, uppercase, muted): chapter headings inside a Section.
- **Caption** (12px): severity badges, size chips, timestamps.
- **Mono** (14.5px, often at 0.9em): repo names, code, diffs, `kbd`, paths.

### Named Rules
**The Legibility Floor Rule.** Never set reading text below 12px or swap the Atkinson faces for a display or condensed face. Readability is a product requirement, not a style.

**The Mono Means Machine Rule.** Monospace is for things a machine reads back: code, repo names, refs, paths, commands, keys.

## Layout

Two layout families. Reading pages (Doctor, simple Settings content) centre in a 44rem column. Working views (Inbox board, PR workspace, Issues) run full width under a sticky 3rem top bar, with resizable sidebars (6px drag handle on the inner edge).

The Inbox and Issues boards are CSS grids of equal lanes (default three) with 16px gaps, inside a section capped at 72rem with 40px side padding, uncapped when a board is present. An Issues Lane is at least 220px wide; when they don't fit, the board scrolls sideways. Lists inside lanes stack with 8px gaps.

Spacing uses a 4px-based scale (s1–s7: 4, 8, 12, 16, 24, 32, 48px). Inner card padding is 12px; lane padding is 12px; dialog padding 16px × 20px.

Breakpoints at 56rem, 48rem and 40rem collapse sidebars and boards; under 40rem resize handles disappear and panes stack.

## Elevation & Depth

The system is flat and tonal at rest: depth comes from stepping surface → pane → raise, plus 1px hairlines. A single soft two-layer shadow is reserved for things that float above the page: menus, popovers (Issue peek), dialogs, toasts. Segmented tabs use a 1px micro-shadow on the active segment to read as pressed-up.

### Shadow Vocabulary
- **Float** (`box-shadow: 0 8px 24px rgb(20 25 35 / 0.12), 0 1px 3px rgb(20 25 35 / 0.08)`; dark: `0 8px 24px rgb(0 0 0 / 0.45), 0 1px 3px rgb(0 0 0 / 0.3)`): menus, popovers, dialogs.
- **Segment lift** (`box-shadow: 0 1px 2px rgb(0 0 0 / 0.12)`): the active segment in a segmented tab control.

### Named Rules
**The Floats Only Rule.** Only elements that sit above the page get a shadow. Cards, lanes and panes never do.

## Shapes

Two radii and a pill. Controls (buttons, inputs, Finding cards, badges, tab tracks) use gently rounded 6px corners; containers (lanes, cards, dialogs, popovers) use 10px. Chips for linked Issues are full pills. Borders are 1px hairlines.

## Components

Quiet and exact: low-contrast resting states, precise borders, a clear accent focus, nothing competing with the content.

### Buttons
- **Shape:** gently rounded (6px), 32px tall in Settings and dialogs.
- **Default:** Raised Grey fill, Ink text, weight 500; hover steps to Hover Grey.
- **Primary:** Review Blue fill, white text (black in dark), weight 600; hover brightens slightly (`filter: brightness(1.08)`).
- **Danger:** Signal Red fill with white text in dialogs; red text only in plain contexts.
- **Ghost / icon:** transparent, Slate text; icon buttons are square at control height.
- **Split button** (`.split`): the review header's Re-run and its arrow, two buttons sharing one hairline. The arrow menu holds everything secondary: model for the next review, Review history, log, delete. An 8px Caution Amber dot inside Re-run means the Review needs attention (Stale, or not complete); the reason is in its tooltip, on hover and keyboard focus. While a review runs, the button is a spinner and Stop, with no dot.
- **Top bar nav:** transparent, Slate text; the current page gets a Raised Grey fill and Ink text.
- **Focus:** 2px Review Blue outline, 1px offset. **Disabled:** 50% opacity.

### Chips
- **Issue chip:** full pill, Raised Grey with a hairline, 13px, single line with ellipsis; click opens a floating peek.
- **Size chip:** 6px radius, 12px weight 600, tinted by Impact (grey before a Review, greyed when Stale).
- **Severity badge:** 6px radius, 12px weight 700, solid red (must fix), Amber Ink (should fix) or blue (improvement) with on-chip text.
- **Impact chip:** full pill, Raised Grey, Ink text 12px weight 600 ("High impact"), colour only in an 8px square mark (red, amber, green); a Stale verdict hollows the mark and mutes the text.
- **Must-fix badge:** 6px radius, solid Signal Red, on-chip text weight 700 ("3 must-fix"), the verdict's focal point; larger in the Overview's verdict block; outlined and muted when Stale.
- **CI-failing chip:** full pill outlined in Signal Red (no fill, so it never competes with the must-fix badge), the GitHub mark and a red ×; its words are in the tooltip, reachable by keyboard.
- **GitHub state chip:** full pill, Raised Grey, the GitHub mark then GitHub's PR state; first to shrink on a full card foot, down to the mark alone.
- **Rail count:** 20px pill of a Section's open Findings, Raised Grey and Slate, solid red when one is must-fix; the split by severity is in the tooltip.

### Cards / Containers
- **Lane:** Pane Grey, 10px radius, 12px padding, 13px semibold heading. On the Issues board, also a 4px bar on top and an 8px dot before the heading in its Lane colour.
- **Card (PR / Issue):** Desk White, hairline border, 10px radius, 12px padding. The card itself is never selected: its title opens the PR or the Issue peek, `#number` opens GitHub, and each has the standard focus outline. An Issue card shows two labels, then `+N` with the rest in its tooltip, and in the first Lane a Triage button.
- **Shadow Strategy:** none — see Floats Only.

### Inputs / Fields
- **Style:** Desk White fill, hairline (Strong Hairline in Settings/dialogs), 6px radius, inherits body font.
- **Focus:** 2px Review Blue outline, 1px offset.
- **Select** (`Select` in `src/ui.tsx`): the same look as an input, with a chevron; hover and open step to Pane Grey with a Slate border. Its list is the app menu: an option may have an icon, also shown when closed, and one Slate line that says what it does; the check is on the right. Use icons only when they tell the options apart. A choice between on and off is a switch, not a Select.

### Logo
Two code brackets form an eye; its pupil is a speech bubble with a hole. Brackets in Ink, pupil in the accent, each in its light or dark value. No red, amber, green, gradient or text inside the mark. In the app the mark stands without a tile; the app icon puts it on a dark tile. `src-tauri/icons/` has one drawing per size: `icon.svg` from 48px, `icon-small.svg` for 24 and 32px, `icon-16.svg` for 16px. Never shrink the large icon to make the small ones: `tauri icon` on `icon.svg` alone does that.

### Navigation
- **Top bar:** sticky, 3rem, Pane Grey with a bottom hairline; the mark (`Logo` in `src/ui.tsx`, 20px high) and the app name at 18px semibold; page buttons as described above; a Project switcher slot after the title.
- **Side bar:** Pane Grey, icons only, always shown; each icon's name shows in a tooltip.
- **Tooltip** (`Tip` in `src/ui.tsx`): Desk White (Raised Grey in dark) with a Strong Hairline border, Ink text, Float shadow, 13px; 6px radius for a short name, 10px for the Impact one, which shows a Low / Medium / High scale with only the current level coloured and the reason in a Pane Grey "Why" box. Opens at once on hover and on keyboard focus. Use it instead of a native `title` where the words matter.
- **Segmented tabs:** Raised Grey track with 3px inset; active segment is Desk White with Segment lift and Ink text, others Slate.

### Command bar
`Ctrl/Cmd K` on every page (`src/CommandBar.tsx`): a 48rem native dialog on the scrim, Desk White with Float shadow, 12vh from the top. One input, then one list with small Slate group headings. A row has the action's name as its button says it, a muted detail on the right and its key; the active row is Raised Grey. An action that can't be done now is muted, with the reason written out on a second line. With nothing typed it shows what can be done here, then where to go; things to look up (PRs, Issues, Sections, Findings, files, repos) and actions on one card show only while typing. What the app asks to confirm or previews opens that same dialog. A component offers its actions with `useCommands` (`src/commands.ts`), calling the function its button calls: a new button gets a command there.

### Toast
The passing result of an action, or a Review that ended (`toast` in `src/toast.tsx`). Desk White with a Strong Hairline, 10px corners and Float shadow, 13px: a weight-500 title, an optional Slate line, one optional button and a close button. An error, or a Review that ended incomplete or failed, has a Signal Red border. Bottom left, above the pager and away from the chat input and the review header's buttons; in a PR it narrows to the Sections rail, and moves under the header where the panes stack. A success leaves after 5 seconds, an error after at least 12; hover or keyboard focus holds them, and `F6` moves focus there. At most three show. Lasting states, form errors and anything in an open dialog stay where they are, never in a toast.

### Hint
One muted 13px line with an info icon in the top bar, right-aligned before its buttons (`HintLine` in `src/Hints.tsx`), teaching one action. At most one a day in the whole app; it goes for good when the action is done, else comes back a week later. No close button. It takes only the room the controls leave, and hides when its text does not fit.

### Disclosures
Content that starts closed (Fixed and Ignored Findings, Hidden files) sits in a Desk White box with a hairline and 10px corners (`.disc-box`). Each header (`.disc`) is 36px: a chevron, a 13px semibold label and, when it holds a list, a count pill on the right. Neighbouring disclosures share one box, split by a hairline. Findings inside are flat one-line rows, not cards: a Pass Green check marks a Fixed one, which drops its severity; an Ignored one keeps its severity as muted text.

### Finding Card (signature)
The unit of a Review. Desk White, hairline border, 6px radius. On top a Raised Grey row with the severity badge and the semibold title, cut to one line while closed and shown in full when open. Then, in order: the actions (Ask, Ignore, Create issue, ⋯), the file, the explanation, the GitHub links with the posted commit written out. Last come closed rows (`.fold`, the Disclosures header with a muted summary on the right instead of a count): Suggested code, Evidence, Details. A row with nothing in it is left out, and every row is closed again each time the Finding opens. The badge is the only place kind and severity are encoded by colour.

## Do's and Don'ts

### Do:
- **Do** use the CSS custom properties (`--bg`, `--pane`, `--raise`, `--accent`, `--s1`…`--s7`, `--r1`, `--r2`) rather than literal values.
- **Do** design every new surface in light and dark together.
- **Do** give every interactive element the 2px accent focus outline; every action must be reachable by keyboard. A global `:focus-visible` rule in `src/styles.css` gives it to every focusable element (links, buttons, summaries, inputs); an element may replace it only with a focus style at least as visible.
- **Do** separate planes with tonal steps and 1px hairlines.
- **Do** keep motion to the `--fade` (120ms ease-out) opacity transition, honouring reduced motion. The one exception is the Reviewing ring on an Inbox card: it turns while a Run works, and under reduced motion slows to 3s per turn but never stops, since a still ring would read as stuck.

### Don't:
- **Don't** imitate GitHub's own interface; lgtm sits beside GitHub, it isn't a copy of it.
- **Don't** dress AI output in gradients, glows, sparkles or "magic" iconography; a Review is shown as plain, sober content.
- **Don't** build dashboard furniture: KPI card grids, decorative stat tiles or big charts.
- **Don't** add a second accent colour or use red/amber/green outside status meaning.
- **Don't** put shadows on resting cards, lanes or panes.
- **Don't** set reading text below 12px or replace the Atkinson faces.
