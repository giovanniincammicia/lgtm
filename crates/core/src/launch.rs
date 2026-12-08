//! Launch: the triage prompts filled in, and the URLs and commands that open the user's own
//! Claude Code session on them, in a repo's linked clone.

use std::{path::Path, process::Command};

use serde_json::json;

/// The terminal link caps `q` at this many characters.
const LINK_CAP: usize = 5_000;

/// Triage `template` (`triage_issue` with Issue `issue`, or `triage_queue` with None) filled
/// in with the labels of `lanes`. Refused when it would not fit the link.
pub fn prompt(template: &str, issue: Option<u64>, lanes: &[String]) -> Result<String, String> {
    let labels = lanes.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ");
    let text = crate::prompts::fill(template, &json!({ "issue": issue, "labels": labels }))?;
    if text.chars().count() >= LINK_CAP {
        return Err(format!("The triage prompt is {} characters; it must stay under 5,000.", text.chars().count()));
    }
    Ok(text)
}

/// Whether this OS honours the undocumented `folder=` of `claude://code/new` and
/// `claude --handle-uri`. The release smoke checklist checks both on every OS; one that fails
/// there is set false for that OS (`!cfg!(windows)`, say) and triage skips it (ADR 0004).
pub const DESKTOP_FOLDER_LINK: bool = true;
pub const HANDLE_URI: bool = true;

/// The desktop app's Code tab, prefilled (not sent) in `clone`: the system's openers for the
/// link, first one present wins.
pub fn desktop(prompt: &str, clone: &Path) -> Vec<Command> {
    let link = format!("claude://code/new?q={}&folder={}", encode(prompt), encode(&clone.to_string_lossy()));
    open::commands(link).into_iter().map(own_session).collect()
}

/// A terminal session through the CLI's own link handler, never through the system opener
/// (`xdg-open` fails on it on COSMIC).
pub fn terminal(prompt: &str, clone: &Path) -> Command {
    let mut cmd = Command::new("claude");
    cmd.arg("--handle-uri")
        .arg(format!("claude-cli://open?cwd={}&q={}", encode(&clone.to_string_lossy()), encode(prompt)));
    own_session(cmd)
}

/// What "Copy command" puts on the clipboard: runs as-is in the user's shell.
pub fn copy_command(prompt: &str, clone: &Path) -> String {
    let sh = Shell::HOST;
    sh.cd_then(clone, &sh.claude(prompt))
}

/// The shell a copied command is written for. cmd isn't supported.
#[derive(Clone, Copy)]
pub enum Shell {
    /// bash, zsh and friends (macOS and Linux).
    Posix,
    /// Windows PowerShell 5.1 and PowerShell 7.
    PowerShell,
}

impl Shell {
    pub const HOST: Shell = if cfg!(windows) { Shell::PowerShell } else { Shell::Posix };

    /// `s` as one literal word: nothing in it expands.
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

    /// `run` (already quoted) from inside `dir`, and only if the `cd` worked. PowerShell 5.1
    /// has no `&&`, and `-LiteralPath` keeps `[` in folder names from being read as a wildcard.
    pub fn cd_then(self, dir: &Path, run: &str) -> String {
        let dir = self.quote(&dir.to_string_lossy());
        match self {
            Shell::Posix => format!("cd {dir} && {run}"),
            Shell::PowerShell => format!("cd -LiteralPath {dir}; if ($?) {{ {run} }}"),
        }
    }

    /// `claude` with `prompt` as its one argument, intact. PowerShell 5.1 hands `"` to a
    /// program unescaped and 7.3+ escapes it itself, so the command pins the legacy behaviour
    /// (in its own scope) and escapes `"` the way the program's argument parser expects.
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

/// Percent-encodes everything but RFC 3986 unreserved characters.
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
