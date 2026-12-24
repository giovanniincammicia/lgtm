use std::{
    fs::OpenOptions,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub fn save_run_log(dir: &Path, repo: &str, pr: u64, run: i64, text: &str) -> Result<PathBuf, String> {
    let repo = repo.replace(|c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c), "-");
    let name = format!("review-{repo}-{pr}-{run}");
    let mut path = dir.join(format!("{name}.txt"));
    let mut copy = 0;
    let saved = loop {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                copy += 1;
                path = dir.join(format!("{name} ({copy}).txt"));
            }
            file => break file.and_then(|mut f| f.write_all(text.as_bytes())),
        }
    };
    saved.map_err(|e| format!("Couldn't save {}: {e}", path.display()))?;
    Ok(path)
}
