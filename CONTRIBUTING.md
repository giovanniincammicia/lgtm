# Contributing

Issues and pull requests are welcome. There is no contributor agreement: by opening a PR you
license your contribution under the project's [Apache License 2.0](LICENSE) (section 5).

## Build prerequisites

Everywhere: Rust (stable, edition 2024), Node 24 with pnpm, and `cargo-about`, which a release
build uses to write the bundled `THIRD-PARTY-LICENSES`:

```sh
cargo install --locked --features cli cargo-about
```

`cargo test` and `pnpm tauri dev` don't need `cargo-about`; `pnpm tauri build` does. The
licence gate also needs `cargo-deny` (`cargo install --locked cargo-deny`).

Per OS, the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/):

- **Linux**: WebKitGTK 4.1 and friends. On Debian/Ubuntu:
  `sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`
  (add `rpm` to build the `.rpm`).
- **macOS**: Xcode Command Line Tools (`xcode-select --install`). For the universal `.dmg`, add
  both Rust targets: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- **Windows**: Microsoft C++ Build Tools (the "Desktop development with C++" workload) and the
  WebView2 runtime (already on Windows 10 and 11 in most cases).

To run the app you also need `claude`, `gh` and `git`, as in the [README](README.md#requirements).

## Commands

| What | Command |
|---|---|
| Install deps | `pnpm install` |
| Run in dev (hot reload) | `pnpm tauri dev` |
| Frontend type-check + build | `pnpm build` |
| Frontend and script tests | `pnpm test` |
| Rust tests | `cargo test --workspace` (run `pnpm build` first: the app crate embeds `dist/`) |
| Licence gate (Rust, npm) | `cargo deny check licenses`, `pnpm licenses:check` |
| Installers for this OS | `pnpm tauri build --config src-tauri/tauri.bundle.conf.json` (macOS: add `--target universal-apple-darwin`) |
| Install from source (Linux) | `./install.sh` |

CI (`.github/workflows/ci.yml`) runs the tests on Linux, macOS and Windows and the licence gate
on every PR to `main`, and builds every installer on each push to `main`. The gate fails on a GPL, unknown or otherwise
disallowed licence in a dependency (`deny.toml`, `about.toml`, `scripts/licenses.mjs`).

## Code layout

- `crates/core`: `lgtm-core`, all logic. `App` is the one entry point, built from a data dir, a
  log dir, a PATH and a clock. `prompts/` holds the default prompts, `migrations/` the SQLite
  schema, and `diagram-design/` the bundled diagram skill (MIT; its `UPSTREAM` says which
  version and how to update it), compiled into the binary. Diagrams are sanitized and checked
  in Rust (`src/diagram_check.rs`), so no Python is needed at runtime.
- `src-tauri`: the thin desktop shell: environment setup, the window, the updater, and Tauri
  commands that wrap `App` methods. `tauri.conf.json` is the base config;
  `tauri.bundle.conf.json` adds `THIRD-PARTY-LICENSES.txt` to installers, and
  `tauri.release.conf.json` turns on the signed updater files for releases.
- `src`: the React + TypeScript frontend, talking to Rust only through Tauri commands.
- `scripts/licenses.mjs`: the npm half of the licence gate and of `THIRD-PARTY-LICENSES`.

## Tests

Tests drive `App` directly. `crates/core/tests/support` builds an `App` over a temp dir with
fake `gh` and `claude` first on its PATH. The fakes are one small Rust binary,
`crates/core/tests/fakes/fake.rs` (built as `lgtm-fake`), that acts as whatever program it is
installed as, so the tests need nothing beyond Rust and git on Linux, macOS and Windows:

- fake `gh` answers fixtures matched against `GH_TOKEN=<token> <args>` (so a fixture can answer
  per account), and records write calls (a `--input -` request body is logged and matched
  after the args) and the `GH_TOKEN` of each call;
- fake `claude` replays a stream-json transcript, or, when scripted, acts as the MCP client of
  a review Run or a chat Thread.

Both record every call for the test to read back. A fake `git` that only prints a version is
there for the Doctor's tests (`install_fake("git")`); everything else runs real git. The fake
system opener (`install_opener()`) stands in for `xdg-open` on Linux and PowerShell on Windows;
macOS opens links through `/usr/bin/open` by its full path, which no fake can replace, so
the five tests that open something are ignored on macOS. Their logic is the same on every OS and
runs on Linux and Windows.

`login_shell_path` and its test are Unix-only: Windows has no login shell.

## Domain docs and design

- `GLOSSARY.md`: the project's vocabulary (Inbox, Run, Section, Finding, Lane, ...). Use these
  words in code, UI text and issues.
- `docs/adr/`: architecture decisions and why they were made. A change that reverses one
  should come with a new ADR.
- `PRODUCT.md` and `DESIGN.md` (with `.impeccable/design.json`): who the app is for and its
  design system. Follow `DESIGN.md` for any UI change.
- `.out-of-scope/`: things deliberately not built, with the reason. Check it before proposing
  a feature.

## Issues and labels

Issues live in [GitHub Issues](https://github.com/giovanniincammicia/lgtm/issues). Triage uses
five labels:

| Label | Meaning |
|---|---|
| `needs-triage` | The maintainer hasn't looked at it yet |
| `needs-info` | Waiting on the reporter for more information |
| `ready-for-agent` | Fully specified; a coding agent can pick it up |
| `ready-for-human` | Needs a person to implement it |
| `wontfix` | Will not be done |

## Pull requests

PRs are squash-merged, and the PR title becomes the commit message on `main`. Releases are
cut from those messages, so the title must be a
[conventional commit](https://www.conventionalcommits.org/): `type(scope)!: summary`, where
`type` is one of `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`,
`chore` or `revert`, the scope is optional, and `!` marks a breaking change. For example
`feat: add X` or `fix(review): keep Y`. A CI check (`.github/workflows/pr-title.yml`) fails
on any other title. Commits inside the PR can be named however you like.

Before opening a PR, run `pnpm test`, `pnpm build` and `cargo test --workspace`.

## Agent-workflow files

`CLAUDE.md`, `docs/agents/` and `.claude/` set up coding agents (such as Claude Code) to work
in this repo: where issues live, what the labels mean, which docs to read. They are optional
helpers. You don't need an agent to contribute, and the files say nothing a human contributor
must follow beyond what is in this file.

## Releasing

Versions follow semver and are worked out from the conventional-commit titles on `main` by
release-please (`release-please-config.json`). Before 1.0, a breaking change bumps the minor
version and a `feat` the patch. release-please keeps a Release PR open on `main` that bumps
`package.json` and the workspace `Cargo.toml` and updates `CHANGELOG.md`. Merging it tags
`v*` and creates a draft GitHub Release; `.github/workflows/release.yml` then builds and
updater-signs the installers on all three OSes and uploads them, with `latest.json`, to the
draft.

For a release with changes users will notice, first update the version and the text in
`src/WhatsNew.tsx`: a popup shows them once after the update. Otherwise leave them.

One-time repo setup, needed before the first release:

- Settings → Actions → General → Workflow permissions: tick "Allow GitHub Actions to create
  and approve pull requests". Without it release-please pushes its branch but fails to open
  the Release PR.
- Generate the updater key with `tauri signer generate`, put the public key in
  `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`), and add the private key and its
  password as the repo secrets `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

Before publishing a draft Release, run the [release smoke checklist](docs/release-checklist.md)
on a real macOS machine and a real Windows machine against the draft's files.
