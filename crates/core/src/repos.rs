//! Local git sources for repos: the user's own clones, found under the Repos folders and linked
//! by `origin`, or a blobless cache clone the app manages. Every git call goes through `git`,
//! which turns hooks off and pins the settings that differ by OS.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{github::ACCOUNT_VARS, spawn::Spawner};

/// How deep under a Repos folder a clone may sit (`root/a/b/clone` is the deepest).
const SCAN_DEPTH: usize = 3;

/// Runs git with `args` in `dir`: long paths on (Windows), no line-ending conversion, and
/// hooks read from the app's empty hooks folder, so none run. With a token, git authenticates
/// through gh as that account; without one, as gh's active account.
pub fn git(spawner: &Spawner, dir: &Path, args: &[&str], token: Option<&str>) -> Result<String, String> {
    let settings = settings(spawner);
    let all: Vec<&str> = settings.iter().map(String::as_str).chain(args.iter().copied()).collect();
    let out = spawner
        .output_with("git", &all, |cmd| {
            cmd.current_dir(dir);
            for var in ACCOUNT_VARS {
                cmd.env_remove(var);
            }
            if let Some(token) = token {
                cmd.env("GH_TOKEN", token);
            }
        })
        .map_err(|e| format!("git could not start: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(stderr.lines().next().unwrap_or("git failed").trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The `-c` settings every git call starts with, the Doctor's `git --version` included.
pub fn settings(spawner: &Spawner) -> Vec<String> {
    let hooks = hooks_path(spawner);
    ["core.longpaths=true", "core.autocrlf=false", &hooks, "credential.helper=", "credential.helper=!gh auth git-credential"]
        .into_iter()
        .flat_map(|s| ["-c".to_owned(), s.to_owned()])
        .collect()
}

fn hooks_path(spawner: &Spawner) -> String {
    format!("core.hooksPath={}", spawner.git_hooks.display())
}

/// A bare blobless clone of `url` at `path`: blobs are fetched when first read. It is built
/// beside `path` and moved in only once complete, so a failed clone leaves nothing behind.
pub fn cache_clone(spawner: &Spawner, url: &str, path: &Path, token: Option<&str>) -> Result<(), String> {
    let parent = path.parent().ok_or("a cache clone needs a parent folder")?;
    let partial = PathBuf::from(format!("{}.partial", path.display()));
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    let partial_arg = partial.to_str().ok_or("cache path is not valid UTF-8")?;
    // `clone -c` also keeps hooks off in the new repo's own config.
    let hooks = hooks_path(spawner);
    let args = ["clone", "--quiet", "--bare", "--filter=blob:none", "-c", &hooks, url, partial_arg];
    if let Err(e) = git(spawner, parent, &args, token) {
        let _ = fs::remove_dir_all(&partial);
        return Err(format!("clone {url}: {e}"));
    }
    fs::rename(&partial, path).map_err(|e| format!("move cache clone into {}: {e}", path.display()))
}

/// Every clone under `roots` (up to `SCAN_DEPTH` levels down) whose `origin` is on
/// github.com, as (owner/name, path).
pub fn find_clones(spawner: &Spawner, roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut dirs = Vec::new();
    for root in roots {
        walk(root, 0, &mut dirs);
    }
    dirs.into_iter().filter_map(|dir| Some((origin(spawner, &dir)?, dir))).collect()
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() {
        found.push(dir.to_path_buf());
        return;
    }
    if depth == SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut subdirs: Vec<PathBuf> = entries
        .flatten()
        // Symlinks are skipped so a link loop can't make the scan endless.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    for sub in subdirs {
        walk(&sub, depth + 1, found);
    }
}

/// owner/name of the clone's `origin`, when it is a github.com repo.
pub fn origin(spawner: &Spawner, dir: &Path) -> Option<String> {
    let url = git(spawner, dir, &["remote", "get-url", "origin"], None).ok()?;
    github_repo(url.trim())
}

fn github_repo(url: &str) -> Option<String> {
    let rest = ["https://github.com/", "http://github.com/", "ssh://git@github.com/", "git@github.com:", "git://github.com/"]
        .iter()
        .find_map(|p| url.strip_prefix(p))?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    match rest.split('/').collect::<Vec<_>>()[..] {
        [owner, name] if !owner.is_empty() && !name.is_empty() => Some(format!("{owner}/{name}")),
        _ => None,
    }
}

/// Fetches PR `number`'s head and its base branch from `origin` into `refs/lgtm/<n>/head`
/// and `/base` of `source`, then checks the head out, detached, in the worktree at `worktree`
/// (made on first use). Only `refs/lgtm/` and the worktree change: no branch,
/// remote-tracking ref, FETCH_HEAD, index or working tree of `source` is touched.
pub fn pr_worktree(
    spawner: &Spawner,
    source: &Path,
    worktree: &Path,
    number: u64,
    base: &str,
    token: Option<&str>,
) -> Result<(), String> {
    let head_ref = format!("+refs/pull/{number}/head:refs/lgtm/{number}/head");
    let base_ref = format!("+refs/heads/{base}:refs/lgtm/{number}/base");
    // An empty --refmap keeps git from also updating origin's remote-tracking branches.
    let fetch = ["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--no-auto-maintenance", "--refmap="];
    git(spawner, source, &[&fetch[..], &["origin", &head_ref, &base_ref]].concat(), token)
        .map_err(|e| format!("fetch PR #{number}: {e}"))?;
    let head = format!("refs/lgtm/{number}/head");
    // A worktree whose repo went away (a cleared cache clone) is made again.
    if worktree.exists() && git(spawner, worktree, &["rev-parse", "--git-dir"], None).is_err() {
        fs::remove_dir_all(worktree).map_err(|e| format!("remove {}: {e}", worktree.display()))?;
    }
    if worktree.exists() {
        git(spawner, worktree, &["checkout", "--quiet", "--force", "--detach", &head], token)?;
    } else {
        git(spawner, source, &["worktree", "prune"], None)?;
        let path = worktree.to_str().ok_or("worktree path is not valid UTF-8")?;
        git(spawner, source, &["worktree", "add", "--quiet", "--detach", path, &head], token)?;
    }
    Ok(())
}

/// Removes the lock files a git killed mid-checkout leaves in each PR worktree under `root`
/// (`<owner>/<name>/<number>`), which would fail every later checkout. Only safe at launch,
/// before any git of ours runs.
pub fn clear_stale_locks(root: &Path) {
    let dirs = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    for worktree in dirs(root).iter().flat_map(|o| dirs(o)).flat_map(|n| dirs(&n)) {
        let Ok(link) = fs::read_to_string(worktree.join(".git")) else { continue };
        let Some(git_dir) = link.trim().strip_prefix("gitdir: ") else { continue };
        for lock in ["index.lock", "HEAD.lock"] {
            let _ = fs::remove_file(Path::new(git_dir).join(lock));
        }
    }
}
