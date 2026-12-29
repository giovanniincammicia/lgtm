# Release smoke checklist

Run before publishing each Release, once on a real macOS machine and once on a real Windows
machine, using the files on the **draft** Release (not a local build). CI builds and tests
on all three OSes and launches the Linux `.deb`, but it never clicks through the app, and the
pieces below have only been exercised on Linux.

Copy the list into a comment on the release PR, one copy per OS, tick as you go, and note the
OS version and CPU (Apple Silicon or Intel; x64 or Arm).

**What a failure means.** Anything in sections 1–9 that fails blocks the release: fix it and
cut a new draft. The exception is the three undocumented Claude Code behaviours in section 10
(ADR 0004): if one fails on an OS, that feature falls back to "copy command" there, and the
release goes ahead. Section 10 says what to change for each one.

**You need:** a GitHub account with `gh` logged in, Claude Code installed with the native
installer and logged in, the Claude desktop app installed, a repo with an open PR you can
review (a throwaway repo is fine), a local clone of it, and one open Issue without a Lane label.
For section 11, the previous release installed.

## 1. Install and first launch

macOS (`.dmg`, universal, ad-hoc signed, not notarised):

- [ ] The `.dmg` opens and the app drags into Applications.
- [ ] First open is blocked by Gatekeeper ("cannot be verified" / "damaged"); it opens after
      System Settings → Privacy & Security → Open Anyway. Note the exact wording, so the
      README can say it.
- [ ] `codesign -dv /Applications/lgtm.app` reports `Signature=adhoc`, and
      `lipo -archs /Applications/lgtm.app/Contents/MacOS/lgtm` lists `x86_64 arm64`.

Windows (NSIS `.exe`, per-user, unsigned):

- [ ] SmartScreen warns about an unrecognised app; More info → Run anyway proceeds.
- [ ] The installer asks for no admin rights (no UAC prompt) and installs under
      `%LOCALAPPDATA%`, not `Program Files`.
- [ ] On a machine without WebView2 (or note "already present"), the installer fetches it and
      the app starts.
- [ ] The app appears in Start and in Settings → Apps; uninstalling from there removes it.

Both:

- [ ] Launching opens the window with no console window or terminal flashing up (Windows),
      also when Runs or chats start child processes later.
- [ ] Data lands in the OS's own folders: macOS `~/Library/Application Support/lgtm`,
      `~/Library/Caches/lgtm`, `~/Library/Logs/lgtm`; Windows `%LOCALAPPDATA%\lgtm`. Nothing
      appears under `~/.local` or `~/.config`.

## 2. Setup page and Doctor

- [ ] First launch shows the setup page. Tools lists `gh`, `claude` and `git` as found.
- [ ] Temporarily break `gh` (log out with `gh auth logout`) and relaunch: the setup page
      blocks with a fix. Log back in; the block clears.
- [ ] Set a Repos folder to the folder holding the test clone; the repo is found, with
      Auto-review unticked. Finish setup.
- [ ] Settings → Doctor shows every check passing. Fix text names this OS (`brew` on macOS;
      `winget` and the PowerShell install line on Windows).
- [ ] Windows only: with an npm-installed `claude` (`claude.cmd`) first on PATH, the Doctor
      flags it. Skip if you can't set that up; note it.
- [ ] Windows only: a `claude` installed after the app started is not seen until the app
      restarts, and the Doctor's fix says so.

## 3. Review Run (spawn, relay, cancel)

- [ ] Open the test PR from the Inbox and Generate review. The Run streams progress and ends
      with Sections, Changes and Findings. (This exercises the MCP relay: Unix socket on
      macOS, named pipe on Windows.)
- [ ] Re-run, then Stop it partway. It stops within a few seconds, the Run is marked
      Incomplete, and the app stays responsive. On Windows this is the named-pipe hang-up
      waking a blocked read; a hang here is the bug.
- [ ] Start a Run and quit the app while it runs. No `claude` or `lgtm --mcp-relay` processes
      are left (Activity Monitor / Task Manager → Details). On relaunch the Run shows as
      Interrupted.
- [ ] Start a Run and kill the app hard (`kill -9` on macOS; Task Manager → End task on
      `lgtm.exe` on Windows). Note whether its `claude` children are left running. On
      Windows they run in a job object and should die with the app.
- [ ] Windows only: right-click → Run as administrator and do one Run. It completes (the
      pipe's owner-only access must still admit the relay when the owner is elevated).
- [ ] Windows only: the Review shows no spurious whole-file changes on files with CRLF line
      endings, and a repo with deep paths (the worktree path over 260 characters, if you have
      one) reviews without a "Filename too long" error.
- [ ] With the window behind another app, a review that ends shows one OS notification (macOS may ask
      for permission first) and no message in the app; clicking it brings the window forward. With
      the window in front, only the message in the app shows. A review you stop shows neither.

## 4. Chat

- [ ] Start a Thread on a Finding, send a message, get a reply. Stop a reply partway; it stops.
- [ ] A Proposal from the Thread applies to the Review.
- [ ] Delete the Thread (see also section 10, folder name).

## 5. Opener

- [ ] Open on GitHub opens the PR in the default browser.
- [ ] Settings → About → Licences opens `LICENSE.txt`, `NOTICE.txt` and
      `THIRD-PARTY-LICENSES.txt` in a text viewer. Note what opened them.
- [ ] Set Settings → Open in editor with to an editor whose path has a space (for example
      `"C:\Program Files\Microsoft VS Code\Code.exe" -g {file}:{line}` or
      `"/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code" -g {file}:{line}`).
      Open in editor opens the file at the line, and the editor stays open after quitting lgtm.

## 6. Copied commands

The app copies commands for zsh/bash on macOS and for PowerShell on Windows (5.1 and 7; `cmd`
is not supported).

- [ ] Issues → Copy triage command, paste into the terminal: it `cd`s into the clone and
      starts `claude` with the prompt intact (quotes, backticks and `$` in the prompt arrive
      unexpanded). On Windows, try both Windows PowerShell 5.1 and PowerShell 7.
- [ ] Same with a clone in a folder whose name has a space, a `'` and (Windows) a `[`.
- [ ] Chat → Thread settings (gear) → Copy terminal command resumes the Thread's session in a terminal.
- [ ] Move or rename the clone folder, then paste a copied triage command: the `cd` fails
      visibly. On Windows note whether `claude` still starts in the wrong folder (PowerShell
      `;` doesn't stop on a failed `cd`); if it does, open an issue.

## 7. Diagrams

- [ ] The Review's Sections show their diagrams, in the app's colours and fonts, readable in
      both the light and dark theme (switch the OS theme).

## 8. Repos, Projects and Issues

- [ ] Create a Project with the test repo; the Issues board shows its Lanes.
- [ ] Turn Auto-review on for the repo; a new PR in To review starts a Run by itself.

## 9. Update setting

- [ ] Settings → Check for updates is on by default; turned off, relaunching makes no update
      request and shows no notice.

## 10. Undocumented Claude Code behaviours

These three rely on behaviour Claude Code doesn't document (ADR 0004). A failure here does
**not** block the release: it degrades to copy-command, as described.

**a. `folder=` on `claude://code/new`** (Settings → Open triage in: the desktop app)

- [ ] Triage an Untriaged Issue. The Claude desktop app opens on a new Code session, with the
      triage prompt prefilled (not sent), in the repo's linked clone.
- If it opens in the wrong folder or not at all: set `launch::DESKTOP_FOLDER_LINK` to false
  for this OS (`!cfg!(target_os = "macos")` or `!cfg!(windows)`) in
  `crates/core/src/launch.rs`, so triage goes straight to the terminal. A visible failure (the
  opener exits non-zero) already falls through on its own.

**b. `claude --handle-uri`** (Open triage in: a terminal, and the desktop fallback)

- [ ] Switch Open triage in to the terminal and Triage again. A terminal opens with Claude
      Code in the linked clone and the prompt prefilled.
- If `claude` exits 0 and nothing opens, or it opens in the wrong folder: set
  `launch::HANDLE_URI` to false for this OS, so triage hands back the command and copies it.
- [ ] With both links working or switched off, the Triage note says where it opened, and
      "Copy command" beside Triage always works.

**c. The session folder name under `~/.claude/projects/`**

- [ ] After chatting in a Thread (section 4), find the session in `~/.claude/projects/`
      (`%USERPROFILE%\.claude\projects\` on Windows). Its folder name is the PR worktree's
      path with every character but ASCII letters and digits turned into `-` (on Windows,
      `C:\Users\…` becomes `C--Users-…`).
- [ ] Deleting the Thread removes that session's `.jsonl` file and folder.
- If the name differs: deleting a Thread leaves the session files behind; nothing else breaks.
  Open an issue with the real name; no release change is needed.

## 11. Right after publishing: updater

The updater reads `latest.json` from the latest **published** Release, so this can only run
once the Release is out. Skip it for the first release (nothing to update from).

- [ ] With the previous release installed and launched, the Inbox shows the update notice
      with Update and Later. Later hides it until next launch.
- [ ] Update downloads, installs and restarts into the new version (Settings → About shows
      it). macOS: note whether Gatekeeper blocks the updated app again. Windows: the NSIS
      update runs without a UAC prompt.
- [ ] If the release has a "What's new" text (`src/WhatsNew.tsx`), it shows once after the update and
      not at the next launch.
- If this fails, the published Release stays (the old version keeps working), but fix it in a
  patch release and say in its notes that the previous version needs a manual install.
