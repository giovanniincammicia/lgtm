//! Test harness: an `App` over a temp data dir, with fake `gh` and `claude` on its PATH.
//! The fakes are one binary (`tests/fakes/fake.rs`) and keep their state under the harness root.
#![allow(dead_code)]

pub mod remote;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use chrono::{DateTime, TimeZone, Utc};
use lgtm_core::{App, AppConfig};
use tempfile::TempDir;

/// The app as if started from another agent session's shell, by a user with provider
/// settings of their own: only the provider settings may reach a spawned `claude`. Clears
/// whatever this test process inherited first, so recorded env is the same on every machine.
pub fn agent_session_env() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: tests that use this call it before any spawn, so no thread reads the env
    // while it is written.
    ONCE.call_once(|| unsafe {
        for (key, _) in std::env::vars() {
            if key.starts_with("CLAUDE") || key.starts_with("DISABLE_") || key.starts_with("ANTHROPIC") {
                std::env::remove_var(key);
            }
        }
        for (k, v) in SESSION_MARKERS.iter().chain(&PROVIDER_ENV) {
            std::env::set_var(k, v);
        }
    });
}

pub const SESSION_MARKERS: [(&str, &str); 4] = [
    ("CLAUDECODE", "1"),
    ("CLAUDE_CODE_ENTRYPOINT", "claude-desktop"),
    ("CLAUDE_CODE_SSE_PORT", "4242"),
    ("CLAUDE_CODE_SESSION_ID", "s-1"),
];

pub const PROVIDER_ENV: [(&str, &str); 4] = [
    ("ANTHROPIC_BASE_URL", "https://proxy.example.test"),
    ("CLAUDE_CODE_USE_BEDROCK", "1"),
    ("CLAUDE_CONFIG_DIR", "/home/someone/.claude-work"),
    ("DISABLE_MICROCOMPACT", "1"),
];

pub struct Harness {
    pub root: TempDir,
    pub now: Arc<Mutex<DateTime<Utc>>>,
}

impl Harness {
    pub fn new() -> Harness {
        // Resolved on Unix, so a child's cwd reads back as the path the test built (macOS's
        // temp folder is under the /var -> /private/var symlink). Not on Windows, where it
        // would turn into a \\?\ path.
        #[cfg(unix)]
        let root = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        #[cfg(windows)]
        let root = tempfile::tempdir().unwrap();
        for dir in ["data", "logs", "bin", "fixtures/gh", "home"] {
            fs::create_dir_all(root.path().join(dir)).unwrap();
        }
        let h = Harness {
            root,
            now: Arc::new(Mutex::new(Utc.with_ymd_and_hms(2026, 10, 18, 9, 0, 0).unwrap())),
        };
        for fake in ["gh", "claude"] {
            h.install_fake(fake);
        }
        h
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.path().join(rel)
    }

    pub fn data_dir(&self) -> PathBuf {
        self.path("data")
    }

    /// What every git call the app makes starts with: long paths on, no line-ending
    /// conversion, and hooks read from the app's own hooks folder, which must be empty.
    pub fn git_prefix(&self) -> String {
        let hooks = self.data_dir().join("git-hooks");
        assert_eq!(fs::read_dir(&hooks).unwrap().count(), 0, "the hooks folder is empty");
        format!("-c core.longpaths=true -c core.autocrlf=false -c core.hooksPath={} ", hooks.display())
    }

    pub fn log_dir(&self) -> PathBuf {
        self.path("logs")
    }

    /// Cache clones and PR worktrees.
    pub fn cache_dir(&self) -> PathBuf {
        self.path("cache")
    }

    /// Edited prompts.
    pub fn config_dir(&self) -> PathBuf {
        self.path("config")
    }

    /// The user's home as the app sees it (Claude Code plugins).
    pub fn home(&self) -> PathBuf {
        self.path("home")
    }

    /// PATH holds the fakes' dir first (the fakes find the harness root from it), then only
    /// where the real git is: `/usr/bin` and `/bin`, or on Windows git's own folder.
    pub fn path_var(&self) -> String {
        let mut dirs = vec![self.path("bin")];
        if cfg!(windows) {
            let path = std::env::var_os("PATH").unwrap_or_default();
            dirs.extend(std::env::split_paths(&path).find(|d| d.join("git.exe").is_file()));
        } else {
            dirs.extend(["/usr/bin".into(), "/bin".into()]);
        }
        std::env::join_paths(dirs).unwrap().into_string().unwrap()
    }

    pub fn app(&self) -> App {
        self.app_with(|_| {})
    }

    /// An `App` whose config the test adjusts first.
    pub fn app_with(&self, adjust: impl FnOnce(&mut AppConfig)) -> App {
        let now = self.now.clone();
        let mut config = AppConfig {
            data_dir: self.data_dir(),
            log_dir: self.log_dir(),
            cache_dir: self.cache_dir(),
            config_dir: self.config_dir(),
            home: self.home(),
            path: self.path_var().into(),
            path_source: "test".into(),
            login_shell_failure: None,
            clock: Arc::new(move || *now.lock().unwrap()),
            anthropic_api_key: false,
            // Cache clones come from bare repos a test builds here, never from github.com.
            github_git: url::Url::from_directory_path(self.path("remotes")).unwrap().into(),
            mcp_relay: vec![env!("CARGO_BIN_EXE_lgtm-mcp").into()],
        };
        adjust(&mut config);
        App::new(config).unwrap()
    }

    /// Fake `gh` answers with the first fixture whose `<name>.match` text appears in its args.
    pub fn gh_fixture(&self, name: &str, matches: &str, stdout: &str) {
        let dir = self.path("fixtures/gh");
        fs::write(dir.join(format!("{name}.match")), matches).unwrap();
        fs::write(dir.join(format!("{name}.out")), stdout).unwrap();
    }

    /// A fixture that makes fake `gh` fail with `stderr`.
    pub fn gh_fixture_err(&self, name: &str, matches: &str, stderr: &str) {
        self.gh_fixture(name, matches, "");
        fs::write(self.path("fixtures/gh").join(format!("{name}.err")), stderr).unwrap();
    }

    /// Fake `gh auth status` lists these github.com accounts (login, active), each with a
    /// token `gho_<login>` from `gh auth token --user <login>` and answering `gh api user`
    /// as itself.
    pub fn gh_accounts(&self, accounts: &[(&str, bool)]) {
        let tsv: String = accounts.iter().map(|(l, a)| format!("{l}\t{a}\tsuccess\n")).collect();
        self.gh_fixture("auth-status", "auth status", &tsv);
        for (login, _) in accounts {
            self.gh_fixture(&format!("token-{login}"), &format!("--user {login}"), &format!("gho_{login}\n"));
            self.gh_fixture(&format!("user-{login}"), &format!("GH_TOKEN=gho_{login} api user"), &format!("{login}\n"));
        }
    }

    /// What fake `claude --version` prints.
    pub fn claude_version(&self, version: &str) {
        fs::write(self.path("fixtures/claude.version"), format!("{version}\n")).unwrap();
    }

    /// Fake `claude auth status` reports a subscription login (exit 0); without this it exits 1.
    pub fn claude_logged_in(&self) {
        self.claude_logged_in_with("claude.ai", "firstParty");
    }

    /// Fake `claude auth status` reports a login by this `authMethod` and `apiProvider`.
    pub fn claude_logged_in_with(&self, method: &str, provider: &str) {
        let status = serde_json::json!({"loggedIn": true, "authMethod": method, "apiProvider": provider});
        fs::write(self.path("fixtures/claude.auth"), format!("{status}\n")).unwrap();
    }

    /// Fake `claude` (any call but `--version` and `auth status`) prints this stream-json transcript.
    pub fn claude_transcript(&self, jsonl: &str) {
        fs::write(self.path("fixtures/claude.jsonl"), jsonl).unwrap();
    }

    /// Makes every fake `claude` started in a cwd containing `cwd` start a long-lived
    /// grandchild, write its pid to `grandchild.pid`, and with `wait` block on it.
    pub fn claude_grandchild(&self, cwd: &str, wait: bool) {
        let hook = serde_json::json!({"cwd": cwd, "wait": wait});
        fs::write(self.path("claude.grandchild"), hook.to_string()).unwrap();
    }

    /// Makes fake `claude` act as the review server's MCP client in a Run, following
    /// `steps` (see `run` in `fakes/fake.rs`).
    pub fn claude_script(&self, steps: &serde_json::Value) {
        fs::write(self.path("fixtures/claude.script"), steps.to_string()).unwrap();
    }

    /// What each scripted tool call got back: {"tool", "error", "text"}, in call order.
    pub fn mcp_replies(&self) -> Vec<serde_json::Value> {
        read_lines(&self.path("claude.mcp.jsonl")).iter().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// Every call a fake received: one line of args per call. The system opener's calls are
    /// under "opener", one target per line.
    pub fn calls(&self, fake: &str) -> Vec<String> {
        read_lines(&self.path(&format!("{fake}.calls")))
    }

    /// Every `claude` spawn in order: exact argv, cwd, isolation-relevant env (sorted
    /// `PATH`, `CLAUDE*`, `ANTHROPIC_BASE_URL`, `DISABLE_*` lines) and what it got on stdin.
    pub fn claude_spawns(&self) -> Vec<Spawn> {
        read_lines(&self.path("claude.spawns"))
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let mut parts = line.split('\x1e');
                let mut list = || -> Vec<String> {
                    parts.next().unwrap_or("").split_terminator('\x1f').map(str::to_owned).collect()
                };
                let cwd = list().concat().into();
                Spawn {
                    cwd,
                    argv: list(),
                    env: list(),
                    stdin: fs::read_to_string(self.path(&format!("claude.stdin.{}", i + 1)))
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    /// The `GH_TOKEN` each fake `gh` call ran with ("" when unset), in call order.
    pub fn gh_tokens(&self) -> Vec<String> {
        read_lines(&self.path("gh.tokens"))
    }

    /// Calls the fake `gh` saw that would write to GitHub.
    pub fn gh_writes(&self) -> Vec<String> {
        read_lines(&self.path("gh.writes"))
    }

    /// Installs the fake `name` (gh, claude, git, editor, stay-open) into `bin`.
    pub fn install_fake(&self, name: &str) {
        install_fake(&self.path("bin"), name);
    }

    /// Installs the fake system opener: what the `open` crate runs on this OS. (macOS runs
    /// `/usr/bin/open` by absolute path, so it can't be faked there: tests that open
    /// something are ignored on macOS.)
    pub fn install_opener(&self) {
        self.install_fake(if cfg!(windows) { "powershell" } else { "xdg-open" });
    }

    /// Makes the fake opener fail like an unhandled scheme does.
    pub fn opener_fails(&self) {
        fs::write(self.path("fixtures/opener.fail"), "").unwrap();
    }

    pub fn uninstall_fake(&self, name: &str) {
        fs::remove_file(self.path("bin").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))).unwrap();
    }
}

#[derive(Debug)]
pub struct Spawn {
    pub cwd: PathBuf,
    pub argv: Vec<String>,
    pub env: Vec<String>,
    pub stdin: String,
}

/// Installs the fake binary into `dir` as the program `name`; it acts as what it is called.
/// Linked, not written: writing executables at test time would race other test threads'
/// forks (ETXTBSY). Windows has no such race, and may need a copy across volumes.
pub fn install_fake(dir: &Path, name: &str) -> PathBuf {
    let fake = Path::new(env!("CARGO_BIN_EXE_lgtm-fake"));
    let to = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    #[cfg(unix)]
    std::os::unix::fs::symlink(fake, &to).unwrap();
    #[cfg(windows)]
    fs::hard_link(fake, &to).or_else(|_| fs::copy(fake, &to).map(drop)).unwrap();
    to
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Running and not a zombie.
pub fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    let (program, args) = ("ps", ["-o".to_string(), "stat=".into(), "-p".into(), pid.to_string()]);
    #[cfg(windows)]
    let (program, args) = ("tasklist", ["/NH".to_string(), "/FO".into(), "CSV".into(), "/FI".into(), format!("PID eq {pid}")]);
    let Ok(out) = std::process::Command::new(program).args(args).output() else { return false };
    let stdout = String::from_utf8_lossy(&out.stdout);
    if cfg!(windows) {
        // One CSV row per match: "name","pid",...; none prints an INFO line instead.
        stdout.contains(&format!("\"{pid}\""))
    } else {
        out.status.success() && !stdout.trim_start().starts_with('Z')
    }
}

/// Kills `pid` (a process the test left running).
pub fn kill(pid: u32) {
    let pid = pid.to_string();
    #[cfg(unix)]
    let status = std::process::Command::new("kill").arg(&pid).status();
    #[cfg(windows)]
    let status = std::process::Command::new("taskkill").args(["/F", "/PID", &pid]).status();
    status.unwrap();
}

pub fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
    for _ in 0..500 {
        if let Some(v) = f() {
            return v;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}
