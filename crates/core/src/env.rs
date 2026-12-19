use std::{ffi::OsString, path::PathBuf};
#[cfg(unix)]
use std::{
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

#[cfg(unix)]
const MARK: &str = "__LGTM_PATH__";

// XDG_*_HOME is ignored on Linux so data never moves; Windows uses Local AppData so
// nothing roams.

pub fn data_dir() -> PathBuf {
    std::env::var_os("LGTM_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| os_dir(".local/share", dirs::data_local_dir))
}

pub fn log_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home_dir().join("Library/Logs/lgtm");
    }
    os_dir(".local/state", || dirs::state_dir().or_else(dirs::data_local_dir)).join("logs")
}

pub fn cache_dir() -> PathBuf {
    os_dir(".cache", dirs::cache_dir)
}

pub fn config_dir() -> PathBuf {
    os_dir(".config", dirs::config_local_dir)
}

fn os_dir(linux: &str, other: impl FnOnce() -> Option<PathBuf>) -> PathBuf {
    let base = if cfg!(target_os = "linux") { Some(home_dir().join(linux)) } else { other() };
    base.unwrap_or_default().join("lgtm")
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// Windows has no login shell and its inherited PATH is already the user's.
#[allow(clippy::needless_return)] // the returns pick the platform branch
pub fn app_path() -> (OsString, String, Option<(String, String)>) {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(unix)]
    {
        // Finder may start the app without SHELL; zsh is macOS's default shell, and sh would
        // skip the user's zsh startup files.
        let fallback = if cfg!(target_os = "macos") { "/bin/zsh" } else { "/bin/sh" };
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| fallback.into());
        let shell = Path::new(&shell);
        return match login_shell_path(shell) {
            Ok(path) => (path, format!("from login shell {}", shell.display()), None),
            Err(e) => {
                let source = format!("inherited: login shell {} {e}", shell.display());
                (inherited, source, Some((shell.display().to_string(), e)))
            }
        };
    }
    #[cfg(not(unix))]
    return (inherited, "inherited".into(), None);
}

/// So `gh` and `claude` resolve as in a terminal when started from the desktop launcher.
/// The 5 s timeout: a stuck rc file must not hang startup.
#[cfg(unix)]
pub fn login_shell_path(shell: &Path) -> Result<OsString, String> {
    let child = Command::new(shell)
        .args(["-ilc", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("could not start: {e}"))?;
    let (tx, rx) = mpsc::channel();
    let pid = child.id() as i32;
    thread::spawn(move || tx.send(child.wait_with_output()));
    let Ok(out) = rx.recv_timeout(Duration::from_secs(5)) else {
        // SAFETY: only sends a signal to the group we just created.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
        return Err("took over 5 s".into());
    };
    let out = out.map_err(|e| format!("failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("exited with {}", out.status));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    match text.split(MARK).nth(1) {
        Some(path) if !path.is_empty() => Ok(path.into()),
        _ => Err("printed no PATH".into()),
    }
}
