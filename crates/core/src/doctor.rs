//! The Doctor: setup checks that name every problem and its fix.

use std::{
    io,
    path::PathBuf,
    process::Output,
};

use serde::Serialize;

use crate::{github, spawn::Spawner};

/// git 2.25 has stable partial (blobless) clones and `git worktree`.
const MIN_GIT: (u32, u32) = (2, 25);
/// gh 2.81 added `gh auth status --json`, which reads the accounts.
const MIN_GH: (u32, u32) = (2, 81);

/// One Doctor line: a named setup check, what it found, and how to fix it when it fails.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// Set when `ok` is false.
    pub fix: Option<String>,
    /// lgtm can't be used until this passes: set only on a failed gh (missing, or no account
    /// that works). Every other failure is a warning.
    pub blocks: bool,
}

impl Check {
    fn pass(name: &str, detail: String) -> Check {
        Check { name: name.into(), ok: true, detail, fix: None, blocks: false }
    }

    fn fail(name: &str, detail: String, fix: &str) -> Check {
        Check { name: name.into(), ok: false, detail, fix: Some(fix.into()), blocks: false }
    }

    fn blocking(self) -> Check {
        Check { blocks: !self.ok, ..self }
    }
}

pub fn run(
    spawner: &Spawner,
    folders: Result<Vec<PathBuf>, String>,
    anthropic_api_key: bool,
) -> Vec<Check> {
    let rest = claude_checks(spawner).into_iter().chain([
        git(spawner),
        roots(folders),
        api_key(anthropic_api_key),
    ]);
    gh(spawner).into_iter().chain(rest).collect()
}

/// `claude` and its login: what Review and chat need.
pub fn claude_checks(spawner: &Spawner) -> [Check; 2] {
    [claude(spawner, std::env::consts::OS), claude_login(spawner)]
}

/// The gh checks alone: the tool, then each account. They block when gh is missing or no
/// account works; a broken account beside a working one is a warning.
pub fn gh(spawner: &Spawner) -> Vec<Check> {
    let mut gh = tool(spawner, "gh", &install_gh(std::env::consts::OS)).blocking();
    if gh.ok && major_minor(&gh.detail, "gh version ") < MIN_GH {
        gh = Check::fail("gh", format!("{} is too old", gh.detail), &upgrade_gh(std::env::consts::OS)).blocking();
    }
    if !gh.ok {
        return vec![gh];
    }
    let mut accounts = gh_accounts(spawner);
    if !accounts.iter().any(|c| c.ok) {
        accounts = accounts.into_iter().map(Check::blocking).collect();
    }
    std::iter::once(gh).chain(accounts).collect()
}

/// The Doctor line for a login shell (`shell`, `why`) that could not give its PATH.
pub fn login_shell((shell, why): &(String, String)) -> Check {
    let detail = format!("login shell {shell} {why}, so lgtm uses the PATH it was started with");
    Check::fail("PATH", detail, &startup_files(shell))
}

/// A tool missing while the login shell's PATH could not be read is more likely hidden than
/// not installed: its check says so and points at the shell, keeping whether it blocks.
pub fn not_on_path(check: Check, (shell, why): &(String, String)) -> Check {
    if check.ok || !check.detail.ends_with("not found on PATH") {
        return check;
    }
    let detail = format!("{}: login shell {shell} {why}", check.detail);
    Check { detail, fix: Some(startup_files(shell)), ..check }
}

fn startup_files(shell: &str) -> String {
    format!(
        "lgtm reads PATH from your login shell when it starts. Run `{shell} -ilc exit` in a terminal: it must end \
         within 5 s, without an error and without waiting for input. Fix what stops it in the shell's startup files \
         (such as ~/.zshrc, ~/.zprofile or ~/.bashrc), then restart lgtm."
    )
}

/// How a newly installed tool reaches lgtm: Linux and macOS read the login shell's PATH at
/// startup; Windows uses the PATH lgtm was started with.
fn on_path(os: &str) -> &'static str {
    match os {
        "windows" => ", then restart lgtm so it sees the new PATH.",
        _ => " and make sure it is on your login shell's PATH.",
    }
}

fn install_gh(os: &str) -> String {
    let how = match os {
        "windows" => " (`winget install --id GitHub.cli --source winget`)",
        "macos" => " (`brew install gh`)",
        _ => " from your package manager",
    };
    format!("Install GitHub CLI (gh){how}{}", on_path(os))
}

fn upgrade_gh(os: &str) -> String {
    let how = match os {
        "windows" => " (`winget upgrade --id GitHub.cli`)",
        "macos" => " (`brew upgrade gh`)",
        _ => " from your package manager",
    };
    format!("Upgrade GitHub CLI (gh) to 2.81 or newer{how}, then Check again.")
}

fn install_claude(os: &str) -> String {
    let how = match os {
        "windows" => "in PowerShell, run `irm https://claude.ai/install.ps1 | iex`",
        _ => "run `curl -fsSL https://claude.ai/install.sh | bash`",
    };
    format!("Install claude with the native installer: {how}{}", on_path(os))
}

/// `claude`, or the `.cmd` shim an npm install leaves on Windows, which lgtm cannot start
/// (only `.exe` files are found by name).
fn claude(spawner: &Spawner, os: &str) -> Check {
    let check = tool(spawner, "claude", &install_claude(os));
    if check.ok || check.detail != "claude not found on PATH" {
        return check;
    }
    let shim = std::env::split_paths(spawner.path()).map(|d| d.join("claude.cmd")).find(|p| p.is_file());
    match shim {
        Some(shim) => Check::fail(
            "claude",
            format!("found only {}, a shim lgtm cannot start", shim.display()),
            &format!("{} Then uninstall the npm package.", install_claude(os)),
        ),
        None => check,
    }
}

fn roots(folders: Result<Vec<PathBuf>, String>) -> Check {
    let name = "Repos folders";
    let roots = match folders {
        Ok(r) => r,
        Err(e) => return Check::fail(name, e, "Set the Repos folders again in Settings."),
    };
    if roots.is_empty() {
        return Check::pass(name, "none: reviews use a cache clone of each repo".into());
    }
    let show = |p: &PathBuf| p.display().to_string();
    let missing: Vec<String> = roots.iter().filter(|p| !p.is_dir()).map(show).collect();
    if missing.is_empty() {
        Check::pass(name, roots.iter().map(show).collect::<Vec<_>>().join(", "))
    } else {
        let fix = "Create these folders, or change the Repos folders in Settings.";
        Check::fail(name, format!("missing: {}", missing.join(", ")), fix)
    }
}

/// Information only: an API-key login is supported, and the key stays in every child's
/// environment, as the user set it.
fn api_key(set: bool) -> Check {
    let name = "ANTHROPIC_API_KEY";
    if set {
        Check::pass(name, "set: claude bills this API key, not a subscription".into())
    } else {
        Check::pass(name, "not set".into())
    }
}

/// How `claude` is logged in. Only a subscription login has the 5-hour window the
/// subscription guard watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginKind {
    Subscription,
    ApiKey,
    Bedrock,
    Vertex,
    /// Any other method `claude auth status` names.
    Other,
}

/// The login `claude auth status` reports, with its `authMethod` as printed; `None` when
/// logged out or unreadable.
fn login(spawner: &Spawner) -> Option<(LoginKind, String)> {
    let out = spawner.output("claude", &["auth", "status"]).ok().filter(|o| o.status.success())?;
    let status: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let method = status["authMethod"].as_str().unwrap_or("unknown").to_owned();
    let kind = match (status["apiProvider"].as_str(), method.as_str()) {
        (Some("bedrock"), _) => LoginKind::Bedrock,
        (Some("vertex"), _) => LoginKind::Vertex,
        (_, "claude.ai") => LoginKind::Subscription,
        (_, "api_key") => LoginKind::ApiKey,
        _ => LoginKind::Other,
    };
    Some((kind, method))
}

pub(crate) fn login_kind(spawner: &Spawner) -> Option<LoginKind> {
    login(spawner).map(|(kind, _)| kind)
}

/// `claude auth status` exits 0 only when logged in. Credentials themselves are never read.
fn claude_login(spawner: &Spawner) -> Check {
    let name = "claude login";
    if let Some((kind, method)) = login(spawner) {
        let how = match kind {
            LoginKind::Subscription => "a subscription".into(),
            LoginKind::ApiKey => "an API key".into(),
            LoginKind::Bedrock => "Amazon Bedrock".into(),
            LoginKind::Vertex => "Google Vertex AI".into(),
            LoginKind::Other => method,
        };
        return Check::pass(name, format!("logged in with {how}"));
    }
    match spawner.output("claude", &["auth", "status"]) {
        Ok(_) => Check::fail(name, "not logged in".into(), "Run `claude auth login` in a terminal."),
        out => Check::fail(name, explain("claude", "auth status", out).unwrap_err(), "Install claude first."),
    }
}

fn tool(spawner: &Spawner, name: &str, fix: &str) -> Check {
    match version(spawner, name) {
        Ok(v) => Check::pass(name, v),
        Err(e) => Check::fail(name, e, fix),
    }
}

/// One check per github.com account: calls the API as that account and expects to be it.
fn gh_accounts(spawner: &Spawner) -> Vec<Check> {
    let login = "Run `gh auth login` in a terminal.";
    let accounts = match github::accounts(spawner) {
        Ok(a) if a.is_empty() => return vec![Check::fail("gh accounts", "gh is not logged in".into(), login)],
        Ok(a) => a,
        Err(e) => return vec![Check::fail("gh accounts", e, login)],
    };
    accounts
        .into_iter()
        .map(|a| {
            let name = format!("gh account {}", a.login);
            let fix = format!("Run `gh auth login -h github.com -w` in a terminal and sign in as {}.", a.login);
            match github::gh_as(spawner, &a.login, &["api", "user", "--jq", ".login"]) {
                Ok(login) if login.trim() == a.login => Check::pass(&name, format!("signed in as {}", a.login)),
                // a valid token answering as someone else means GH_TOKEN was replaced on the way, not that it expired
                Ok(login) => Check::fail(
                    &name,
                    format!("answered as {} instead", login.trim()),
                    "The `gh` on your PATH replaces the GH_TOKEN lgtm passes (often a wrapper script). Make it keep GH_TOKEN when already set.",
                ),
                Err(e) => Check::fail(&name, e, &fix),
            }
        })
        .collect()
}

fn git(spawner: &Spawner) -> Check {
    let fix = "Upgrade git to 2.25 or newer.";
    let settings = crate::repos::settings(spawner);
    let args: Vec<&str> = settings.iter().map(String::as_str).chain(["--version"]).collect();
    let v = match explain("git", "--version", spawner.output("git", &args)) {
        Ok(v) => v,
        Err(e) => return Check::fail("git", e, fix),
    };
    if major_minor(&v, "git version ") >= MIN_GIT {
        Check::pass("git", v)
    } else {
        Check::fail("git", format!("{v} is too old"), fix)
    }
}

/// `2.39` from `<prefix>2.39.2.windows.1`; (0, 0) when unreadable.
fn major_minor(v: &str, prefix: &str) -> (u32, u32) {
    let mut nums = v.trim_start_matches(prefix).split(['.', ' ']).map(|n| n.parse::<u32>().unwrap_or(0));
    (nums.next().unwrap_or(0), nums.next().unwrap_or(0))
}

/// First line of `<program> --version`, or why it could not be read.
fn version(spawner: &Spawner, program: &str) -> Result<String, String> {
    explain(program, "--version", spawner.output(program, &["--version"]))
}

fn explain(program: &str, what: &str, out: io::Result<Output>) -> Result<String, String> {
    match out {
        Ok(o) if o.status.success() => Ok(first_line(&o.stdout)),
        Ok(o) => Err(format!("{program} {what} failed: {}", first_line(&o.stderr))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(format!("{program} not found on PATH")),
        Err(e) => Err(format!("{program} could not start: {e}")),
    }
}

fn first_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().next().unwrap_or("").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_hidden_by_a_failed_login_shell_keeps_blocking_and_other_failures_keep_their_fix() {
        let failure = ("/bin/zsh".to_owned(), "exited with exit status: 1".to_owned());
        let gh = Check::fail("gh", "gh not found on PATH".into(), "Install gh").blocking();
        let gh = not_on_path(gh, &failure);
        assert!(gh.blocks);
        assert_eq!(gh.detail, "gh not found on PATH: login shell /bin/zsh exited with exit status: 1");
        assert!(gh.fix.unwrap().contains("`/bin/zsh -ilc exit`"));

        let old = not_on_path(Check::fail("gh", "gh version 2.40.0 is too old".into(), "Upgrade gh"), &failure);
        assert_eq!(old.fix.as_deref(), Some("Upgrade gh"));
    }

    #[test]
    fn install_fixes_name_each_os_own_way() {
        assert!(install_claude("windows").contains("install.ps1"));
        assert!(install_claude("windows").contains("restart lgtm"));
        assert!(install_claude("linux").contains("install.sh"));
        assert!(install_claude("linux").contains("login shell's PATH"));
        assert!(install_gh("macos").contains("brew"));
        assert!(install_gh("windows").contains("winget"));
        assert!(install_gh("linux").contains("package manager"));
    }

    #[test]
    fn versions_read_major_and_minor() {
        assert_eq!(major_minor("git version 2.39.2.windows.1", "git version "), (2, 39));
        assert_eq!(major_minor("gh version 2.78.0 (2025-08-21)", "gh version "), (2, 78));
        assert!(major_minor("gh version 2.104.0 (2026-11-12)", "gh version ") >= MIN_GH);
    }
}
