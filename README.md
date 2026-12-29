<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/wordmark-dark.svg">
    <img src="docs/images/wordmark-light.svg" alt="lgtm" height="72">
  </picture>
</h1>

**Understand the PR before you say lgtm.**

lgtm is a desktop app for developers who review a lot of GitHub pull requests, on one account
or several. Its Inbox shows the open PRs you wrote or are asked to review. For each one, your
local Claude Code can write a Review: what the PR does, Section by Section with diagrams, how
much it could break, and a list of Findings. You can chat about any Finding, and nothing is
posted to GitHub until you read the preview and confirm.

It also keeps an Issues board per Project and hands triage to Claude Code.

**Install:** [macOS](#macos) · [Windows](#windows) · [Linux](#linux)

![A Review in lgtm: the PR's Sections on the left, one Section explained with a diagram in the middle, and its Findings on the right](docs/images/review.png)

## What makes lgtm different

AI writes the code now, and we read it pretending to understand it, only because it looks
familiar. lgtm starts from what the PR is trying to do. It groups the related changes and
explains them at a high level, with diagrams.

- **Plain explanations.** Each Section says what changed and why in words that don't need the
  code. The diff is one click away.
- **Before and after, side by side.** When a PR changes a process or a design, you can compare
  the two diagrams:

  ![Two diagrams side by side: how an order ships today, and how it ships with this PR](docs/images/compare.png)

- **Your own `claude` and `gh`.** No lgtm account, and no API key to paste: it uses the logins
  you already have.
- **Local and private.** Reviews and chats are saved on your computer. lgtm has no server and
  collects no data. Your code goes only where your own tools send it: GitHub, and the AI
  provider your Claude Code uses.
- **Reviews that find real problems.** This is the best AI review I have seen: no other tool I
  have tried finds as many real Findings. That is my experience, not a benchmark. The
  [prompts](crates/core/prompts) are reviewed regularly, by people and by AI, and you can edit
  them in Settings.
- **Ask about anything.** Open a chat on a Finding, a Section or a few lines of the diff.
- **You decide what gets posted.** Choose the Findings, edit the text, read the preview, then
  post.
- **Safe on code you don't trust.** The AI that reviews a PR can read files but not change them
  or run commands, and the PR can't change the rules it is reviewed with.

## Requirements

- [Claude Code](https://code.claude.com/docs/en/setup) (`claude`), installed and logged in.
- [GitHub CLI](https://cli.github.com/) (`gh`) 2.81 or newer, installed and logged in. Each
  `gh` account you log in shows up in lgtm.
- [`git`](https://git-scm.com/downloads).

The install steps below have the commands. On first launch a setup page checks all three and
tells you how to fix anything missing. The same checks live on in Settings → Doctor.

## Install

### macOS

lgtm is not notarised by Apple: Apple has not checked it for malware, so macOS blocks it the
first time you open it. Steps 4 and 5 allow it. Do this only if you trust this repo and
downloaded lgtm from its Releases page.

1. Install the requirements and log in, one command at a time. The first installs `git`: skip
   it if `git --version` already works. The second uses [Homebrew](https://brew.sh/).

   ```sh
   xcode-select --install
   brew install gh
   gh auth login
   curl -fsSL https://claude.ai/install.sh | bash
   claude auth login
   ```

   If `claude` is not found, follow what its installer printed about your PATH, then open a new
   Terminal window.
2. Download the `.dmg` from the
   [latest Release](https://github.com/giovanniincammicia/lgtm/releases/latest). The same file
   works on Apple Silicon and Intel.
3. Open it and drag lgtm into Applications.
4. Open lgtm once. macOS blocks it with a message like this (the wording depends on the macOS
   version):

   > **"lgtm" Not Opened**
   >
   > Apple could not verify "lgtm" is free of malware that may harm your Mac or compromise
   > your privacy.

   Click **Done**, not **Move to Trash**.
5. Open System Settings → Privacy & Security, scroll down to the message about lgtm and click
   **Open Anyway**. The button is there for about an hour after step 4. When the warning comes
   back, click **Open** (or **Open Anyway**), and enter your password if macOS asks.
6. From then on lgtm opens normally.

Apple explains the warning in
[Safely open apps on your Mac](https://support.apple.com/en-us/102445).

**With Terminal instead of steps 4 and 5.** This command removes the mark macOS puts on
downloaded files, so macOS no longer blocks lgtm. It changes nothing for other apps.

```sh
xattr -dr com.apple.quarantine /Applications/lgtm.app
```

**After an update.** You should not need these steps again when lgtm updates itself, but this
has not been confirmed on a Mac yet. If macOS blocks the new version, repeat steps 4 and 5. If
you download a new `.dmg` by hand, expect the block again.

### Windows

The installer is not code-signed yet, so Windows warns you before running it. Step 3 allows it.

1. Install the requirements and log in, in PowerShell:

   ```powershell
   winget install --id Git.Git -e --source winget
   winget install --id GitHub.cli --source winget
   irm https://claude.ai/install.ps1 | iex
   ```

   Then open a new PowerShell window, so it finds the new tools:

   ```powershell
   gh auth login
   claude auth login
   ```

   If `claude` is not found, follow what its installer printed about your PATH, then open a new
   PowerShell window.

   Install `claude` this way, not with npm: the `claude.cmd` shim an npm install leaves can't
   be started by name (the Doctor flags it). A `claude` installed inside WSL is not supported.
2. Download the `-setup.exe` (x86_64) from the
   [latest Release](https://github.com/giovanniincammicia/lgtm/releases/latest) and run it.
3. SmartScreen shows **Windows protected your PC**
   ([what it means](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)).
   Click **More info**, then **Run anyway**.
4. Follow the installer. It installs for your user only and asks for no admin rights. If the
   WebView2 runtime is missing, the installer downloads it.

Uninstall from Settings → Apps.

### Linux

1. Install the requirements and log in. Get `gh` from
   [GitHub's own packages](https://github.com/cli/cli/blob/trunk/docs/install_linux.md): the one
   in your distribution can be too old (Ubuntu 24.04 has 2.45). `git` is in every package
   manager. Then run these one at a time:

   ```sh
   gh auth login
   curl -fsSL https://claude.ai/install.sh | bash
   claude auth login
   ```

   If `claude` is not found, follow what its installer printed about your PATH, then open a new
   terminal.
2. Download the file for your distribution (x86_64) from the
   [latest Release](https://github.com/giovanniincammicia/lgtm/releases/latest).
3. Install it, from the folder you downloaded it to:

   - Debian, Ubuntu: `sudo apt install ./lgtm_*_amd64.deb`
   - Fedora: `sudo dnf install ./lgtm-*.x86_64.rpm`
   - openSUSE: `sudo zypper install --allow-unsigned-rpm ./lgtm-*.x86_64.rpm` (the package is
     not signed, and `zypper` stops without that option)
   - Anything else: `chmod +x lgtm_*_amd64.AppImage`, then run it.

**From source.** `./install.sh` in a clone builds a release binary into `~/.local/bin/lgtm` and
adds a launcher entry. It needs the build tools listed in [CONTRIBUTING.md](CONTRIBUTING.md).
Uninstall by deleting `~/.local/bin/lgtm`, `~/.local/share/applications/lgtm.desktop` and
`~/.local/share/icons/hicolor/128x128/apps/lgtm.png`.

## Updates

lgtm checks the latest Release when it starts and, if there's a newer version, shows a notice
in the Inbox with Update and Later. It never updates without asking. For `.deb` and `.rpm`
installs the notice links to the Release page instead, since your package manager owns the
install. Turn the check off with the Check for updates setting; lgtm then makes no update request.

## Where lgtm looks for `claude`, `gh` and `git`

On Linux and macOS lgtm asks your login shell for its PATH (`$SHELL -ilc`), so tools installed
through your shell profile (Homebrew, `~/.local/bin`) are found even when you start lgtm from
the desktop; if that fails it uses the PATH it was started with. On Windows it uses the PATH it
was started with, so a tool installed while lgtm is open is only seen after a restart.

## Where lgtm keeps its files

| | Linux | macOS | Windows |
|---|---|---|---|
| Database | `~/.local/share/lgtm/` | `~/Library/Application Support/lgtm/` | `%LOCALAPPDATA%\lgtm\` |
| Logs | `~/.local/state/lgtm/logs/` | `~/Library/Logs/lgtm/` | `%LOCALAPPDATA%\lgtm\logs\` |
| Clones and PR worktrees | `~/.cache/lgtm/` | `~/Library/Caches/lgtm/` | `%LOCALAPPDATA%\lgtm\` |
| Edited prompts | `~/.config/lgtm/prompts/` | `~/Library/Application Support/lgtm/prompts/` | `%LOCALAPPDATA%\lgtm\prompts\` |

- The database is `lgtm.db`. Set `LGTM_DATA_HOME` to keep it in another folder.
- Logs are one file per day (UTC), kept for 7 days. They hold ids and process errors, not
  review content.
- The prompts folder only holds prompts you changed in Settings; delete a file (or reset it in
  Settings) to go back to the default.

## Reporting bugs

Open an [issue](https://github.com/giovanniincammicia/lgtm/issues/new/choose) with your OS,
the lgtm version (Settings → About) and what Settings → Doctor shows. For security problems,
see [SECURITY.md](SECURITY.md).

## Licence and credits

lgtm is licensed under the [Apache License 2.0](LICENSE). The default review prompt is
adapted from [LaReview](https://github.com/puemos/lareview), and Section diagrams use the
bundled [diagram-design](https://github.com/cathrynlavery/diagram-design) skill, both under
the MIT licence; see [NOTICE](NOTICE). Settings → About → Licences opens the full list of
third-party licences shipped with the app.

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).
