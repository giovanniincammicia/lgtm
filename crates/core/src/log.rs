//! Daily log files, kept 7 days. Callers log ids and process errors only: never review
//! content or tokens.

use std::{fs, io::Write, path::PathBuf};

use chrono::Days;

use crate::Clock;

const KEEP_DAYS: u64 = 7;

pub struct Log {
    dir: PathBuf,
    clock: Clock,
}

impl Log {
    /// Creates the dir and deletes day files older than the retention window.
    pub fn open(dir: PathBuf, clock: Clock) -> Result<Log, String> {
        fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let log = Log { dir, clock };
        log.prune();
        Ok(log)
    }

    pub fn write(&self, line: &str) {
        let now = (self.clock)();
        let file = self.dir.join(format!("{}.log", now.format("%Y-%m-%d")));
        // Logging must never take the app down; a failed write is dropped.
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file) {
            let _ = writeln!(f, "{} {}", now.format("%H:%M:%SZ"), redact(line));
        }
    }

    fn prune(&self) {
        let oldest = (self.clock)().date_naive() - Days::new(KEEP_DAYS - 1);
        let Ok(entries) = fs::read_dir(&self.dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(day) = name.to_str().and_then(|n| n.strip_suffix(".log")) else { continue };
            if chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok_and(|d| d < oldest) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

const TOKEN_PREFIXES: &[&str] = &["github_pat_", "gho_", "ghp_", "ghu_", "ghs_", "ghr_"];

/// Replaces anything shaped like a GitHub token with `[redacted]`.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, prefix)) =
        TOKEN_PREFIXES.iter().filter_map(|p| rest.find(p).map(|i| (i, p))).min_by_key(|(i, _)| *i)
    {
        out.push_str(&rest[..at]);
        out.push_str("[redacted]");
        let tail = &rest[at + prefix.len()..];
        rest = tail.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    }
    out.push_str(rest);
    out
}
