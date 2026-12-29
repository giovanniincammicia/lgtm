use std::{path::Path, process::Command};

use serde_json::json;

/// The terminal link caps `q` at this many characters.
const LINK_CAP: usize = 5_000;

pub fn prompt(template: &str, issue: Option<u64>, lanes: &[String]) -> Result<String, String> {
    let labels = lanes.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ");
    let text = crate::prompts::fill(template, &json!({ "issue": issue, "labels": labels }))?;
    if text.chars().count() >= LINK_CAP {
        return Err(format!("The triage prompt is {} characters; it must stay under 5,000.", text.chars().count()));
    }
    Ok(text)
}

/// `folder=` of `claude://code/new` and `claude --handle-uri` is undocumented: the release smoke
/// checklist checks both on every OS, and one that fails is set false for that OS (ADR 0004).
pub const DESKTOP_FOLDER_LINK: bool = true;
pub const HANDLE_URI: bool = true;

pub fn desktop(prompt: &str, clone: &Path) -> Vec<Command> {
    let link = format!("claude://code/new?q={}&folder={}", encode(prompt), encode(&clone.to_string_lossy()));
    open::commands(link).into_iter().map(own_session).collect()
}

/// Never through the system opener: `xdg-open` fails on it on COSMIC.
pub fn terminal(prompt: &str, clone: &Path) -> Command {
    let mut cmd = Command::new("claude");
    cmd.arg("--handle-uri")
        .arg(format!("claude-cli://open?cwd={}&q={}", encode(&clone.to_string_lossy()), encode(prompt)));
    own_session(cmd)
}

/// Orca's CLI is `orca-ide` on Linux (`orca` is the screen reader there); the name on macOS and
/// Windows is an assumption. It only works for a clone that is an Orca workspace: else it exits non-zero.
pub fn orca(prompt: &str, clone: &Path) -> Command {
    let mut cmd = Command::new(if cfg!(target_os = "linux") { "orca-ide" } else { "orca" });
    cmd.args(["agent", "launch", "--agent", "claude", "--focus", "--worktree"])
        .arg(format!("path:{}", clone.display()))
        .arg("--prompt")
        .arg(prompt);
    own_session(cmd)
}

pub fn copy_command(prompt: &str, clone: &Path) -> String {
    let sh = Shell::HOST;
    sh.cd_then(clone, &sh.claude(prompt))
}

/// cmd isn't supported.
#[derive(Clone, Copy)]
pub enum Shell {
    Posix,
    PowerShell,
}

impl Shell {
    pub const HOST: Shell = if cfg!(windows) { Shell::PowerShell } else { Shell::Posix };

    pub fn quote(self, s: &str) -> String {
        match self {
            Shell::Posix => format!("'{}'", s.replace('\'', r"'\''")),
            // PowerShell also reads the curly single quotes as quotes; doubling escapes each.
            Shell::PowerShell => {
                let mut out = String::from("'");
                for c in s.chars() {
                    if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
                        out.push(c);
                    }
                    out.push(c);
                }
                out + "'"
            }
        }
    }

    /// PowerShell 5.1 has no `&&`, and `-LiteralPath` keeps `[` in folder names from being read
    /// as a wildcard.
    pub fn cd_then(self, dir: &Path, run: &str) -> String {
        let dir = self.quote(&dir.to_string_lossy());
        match self {
            Shell::Posix => format!("cd {dir} && {run}"),
            Shell::PowerShell => format!("cd -LiteralPath {dir}; if ($?) {{ {run} }}"),
        }
    }

    /// PowerShell 5.1 hands `"` to a program unescaped and 7.3+ escapes it itself, so the command
    /// pins the legacy behaviour (in its own scope) and escapes `"` for the program's parser.
    pub fn claude(self, prompt: &str) -> String {
        match self {
            Shell::Posix => format!("claude {}", self.quote(prompt)),
            Shell::PowerShell => {
                // shortcut: assumes PowerShell wraps the argument in quotes (it has whitespace
                // outside any `"`), true of every triage prompt; a bare one would split.
                let mut arg = String::new();
                let mut slashes = 0;
                for c in prompt.chars() {
                    match c {
                        '\\' => slashes += 1,
                        '"' => {
                            arg.push_str(&"\\".repeat(slashes * 2 + 1));
                            slashes = 0;
                        }
                        _ => {
                            arg.push_str(&"\\".repeat(slashes));
                            slashes = 0;
                        }
                    }
                    if c != '\\' {
                        arg.push(c);
                    }
                }
                arg.push_str(&"\\".repeat(slashes * 2)); // before PowerShell's closing quote
                format!("& {{ $PSNativeCommandArgumentPassing = 'Legacy'; claude {} }}", self.quote(&arg))
            }
        }
    }
}

/// The user's own session: no other agent session's markers, the user's provider settings.
fn own_session(mut cmd: Command) -> Command {
    crate::agent::drop_session_markers(&mut cmd);
    cmd
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_shipped_prompts_stay_far_under_the_link_limit() {
        let lanes = crate::triage::default_lanes();
        for name in crate::prompts::LAUNCH {
            let text = super::prompt(crate::prompts::default(name).unwrap(), Some(u64::MAX), &lanes).unwrap();
            assert!(text.len() < 2_000, "{name}");
        }
    }

    use super::Shell;
    use std::path::Path;

    #[test]
    fn orca_launches_claude_with_the_prompt_in_the_clone() {
        let cmd = super::orca("Triage #1", Path::new("/a b"));
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[..5], ["agent", "launch", "--agent", "claude", "--focus"]);
        assert_eq!(args[5..], ["--worktree", "path:/a b", "--prompt", "Triage #1"]);
    }

    const NASTY: &str = "it's $HOME \"q\" ‘x’ `a` b";

    #[test]
    fn powershell_quotes_in_single_quotes_doubling_every_single_quote() {
        assert_eq!(Shell::PowerShell.quote(NASTY), "'it''s $HOME \"q\" ‘‘x’’ `a` b'");
        assert_eq!(
            Shell::PowerShell.cd_then(Path::new(r"C:\My Repos\it's"), "claude 'x'"),
            r"cd -LiteralPath 'C:\My Repos\it''s'; if ($?) { claude 'x' }"
        );
    }

    #[test]
    fn powershell_passes_double_quotes_to_claude_the_same_on_5_1_and_7() {
        // Legacy passing on both, so `"` is escaped for the program's own argument parser.
        assert_eq!(
            Shell::PowerShell.claude(r#"it's "hi" in C:\dir\ and \"x\""#),
            r#"& { $PSNativeCommandArgumentPassing = 'Legacy'; claude 'it''s \"hi\" in C:\dir\ and \\\"x\\\"' }"#
        );
        assert_eq!(Shell::Posix.claude(r#"it's "q""#), r#"claude 'it'\''s "q"'"#);
    }

    #[test]
    fn posix_quotes_in_single_quotes_closing_around_each_single_quote() {
        assert_eq!(Shell::Posix.quote("it's $HOME"), r"'it'\''s $HOME'");
        assert_eq!(Shell::Posix.cd_then(Path::new("/a b"), "claude 'x'"), "cd '/a b' && claude 'x'");
    }

    /// The quoted string comes back unchanged from real bash and zsh.
    #[cfg(unix)]
    #[test]
    fn posix_quoting_survives_bash_and_zsh() {
        for sh in ["bash", "zsh"] {
            let Ok(out) = std::process::Command::new(sh)
                .arg("-c")
                .arg(format!("printf %s {}", Shell::Posix.quote(NASTY)))
                .output()
            else {
                continue; // shell not installed
            };
            assert_eq!(String::from_utf8(out.stdout).unwrap(), NASTY, "{sh}");
        }
    }
}
