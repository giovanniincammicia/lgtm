//! A PR's diff as git builds it in the PR's worktree: head against the merge base with its
//! base branch, noise stripped, cut into Changes with stable IDs. Every count comes from here.

use std::path::Path;

use serde::Serialize;

use crate::{repos::git, spawn::Spawner};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrDiff {
    /// The merge base the diff starts from.
    pub base: String,
    pub head: String,
    /// git's unified patch of the kept files.
    pub patch: String,
    /// Kept files, in the patch's order.
    pub files: Vec<DiffFile>,
    pub changes: Vec<Change>,
    pub stripped: Vec<Stripped>,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiffFile {
    pub path: String,
    /// The path before a rename or copy.
    pub prev_path: Option<String>,
    pub additions: u64,
    pub deletions: u64,
}

/// One block of adjacent changed lines. Line numbers are 1-based; `old_start`/`new_start` are
/// where the block starts on each side even when that side has no lines.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    /// Derived from the file and the changed lines, so a Change keeps its ID while its
    /// content is unchanged, wherever it moves.
    pub id: String,
    pub file: String,
    pub old_start: u64,
    pub new_start: u64,
    pub additions: u64,
    pub deletions: u64,
    /// The Change's `+`/`-` lines as in the patch (the agent's `get_change`).
    #[serde(skip)]
    pub text: String,
}

/// A changed file left out of the diff, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stripped {
    pub path: String,
    pub reason: Noise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Noise {
    Lockfile,
    Generated,
    Vendored,
}

/// Options that pin the patch format whatever the user's git config says, and keep git from
/// running configured diff programs.
const DIFF: &[&str] = &[
    "diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-relative", "-M", "-U3",
    "--src-prefix=a/", "--dst-prefix=b/",
];

/// The diff of the worktree's HEAD against its merge base with `base_ref`.
pub fn build(spawner: &Spawner, worktree: &Path, base_ref: &str, token: Option<&str>) -> Result<PrDiff, String> {
    let head = git(spawner, worktree, &["rev-parse", "HEAD"], None)?.trim().to_owned();
    let base = git(spawner, worktree, &["merge-base", base_ref, &head], None)
        .map_err(|e| format!("no merge base with {base_ref}: {e}"))?
        .trim()
        .to_owned();
    between(spawner, worktree, base, head, token)
}

/// The diff from `base` to `head` (commits the worktree has), as `build` cuts it.
pub fn between(spawner: &Spawner, worktree: &Path, base: String, head: String, token: Option<&str>) -> Result<PrDiff, String> {
    let names = git(spawner, worktree, &[DIFF, &["-z", "--name-status", &base, &head]].concat(), token)?;
    let attrs = match name_status(&names) {
        l if l.is_empty() => String::new(),
        // shortcut: every path is one argument, fine below the OS's ~2 MB argv limit (tens of
        // thousands of files); feed --stdin if a PR ever gets that big.
        l => {
            let args = ["check-attr", "-z", "linguist-generated", "linguist-vendored", "--"];
            git(spawner, worktree, &[&args[..], &l.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>()].concat(), None)?
        }
    };
    let attrs: Vec<&str> = attrs.split('\0').collect();
    let mut listed = Vec::new();
    let mut stripped = Vec::new();
    let mut excluded = Vec::new();
    for (path, prev_path) in name_status(&names) {
        match noise(worktree, &path, &attrs) {
            Some(reason) => {
                excluded.extend(prev_path.iter().chain([&path]).map(|p| format!(":(exclude,literal){p}")));
                stripped.push(Stripped { path, reason });
            }
            None => listed.push((path, prev_path)),
        }
    }
    let excluded: Vec<&str> = excluded.iter().map(String::as_str).collect();
    let patch = git(spawner, worktree, &[DIFF, &[&base, &head, "--"], &excluded].concat(), token)?;
    let blocks = split_patch(&patch);
    if blocks.len() != listed.len() {
        return Err(format!("git listed {} files but patched {}", listed.len(), blocks.len()));
    }
    let mut files = Vec::new();
    let mut changes = Vec::new();
    for ((path, prev_path), block) in listed.into_iter().zip(&blocks) {
        let found = parse_changes(&path, block, &changes);
        let file = DiffFile {
            additions: found.iter().map(|c| c.additions).sum(),
            deletions: found.iter().map(|c| c.deletions).sum(),
            path,
            prev_path,
        };
        files.push(file);
        changes.extend(found);
    }
    Ok(PrDiff {
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        base,
        head,
        patch,
        files,
        changes,
        stripped,
    })
}

const LOCKFILES: &[&str] = &[
    "Cargo.lock", "package-lock.json", "npm-shrinkwrap.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock",
    "bun.lockb", "Gemfile.lock", "poetry.lock", "Pipfile.lock", "uv.lock", "composer.lock", "go.sum",
    "flake.lock", "mix.lock", "Podfile.lock", "pubspec.lock", "packages.lock.json", "gradle.lockfile",
    "Package.resolved",
];
const VENDOR_DIRS: &[&str] = &["vendor", "node_modules", "third_party", "third-party", "bower_components", "Pods"];
const GENERATED_SUFFIXES: &[&str] = &[
    ".min.js", ".min.css", ".js.map", ".css.map", ".pb.go", ".pb.h", ".pb.cc", "_pb2.py", "_pb2.pyi", ".g.dart",
    ".freezed.dart",
];

/// Why `path` is noise, if it is. The repo's `linguist-generated` / `linguist-vendored`
/// attributes (`check-attr -z` output split on NUL in `attrs`) win over the built-in rules either way.
fn noise(worktree: &Path, path: &str, attrs: &[&str]) -> Option<Noise> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if LOCKFILES.contains(&name) {
        return Some(Noise::Lockfile);
    }
    let attr = |key: &str| {
        attrs.chunks(3).find(|f| f.len() == 3 && f[0] == path && f[1] == key).and_then(|f| match f[2] {
            "set" | "true" => Some(true),
            "unset" | "false" => Some(false),
            _ => None,
        })
    };
    let dirs = &path.split('/').collect::<Vec<_>>()[..];
    if attr("linguist-vendored").unwrap_or_else(|| dirs[..dirs.len() - 1].iter().any(|d| VENDOR_DIRS.contains(d))) {
        return Some(Noise::Vendored);
    }
    let generated = attr("linguist-generated").unwrap_or_else(|| {
        GENERATED_SUFFIXES.iter().any(|s| name.ends_with(s)) || has_generated_marker(&worktree.join(path))
    });
    generated.then_some(Noise::Generated)
}

/// The head version starts with a code generator's marker. A deleted file has none.
fn has_generated_marker(file: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 1024];
    let Ok(n) = std::fs::File::open(file).and_then(|mut f| f.read(&mut head)) else { return false };
    let text = String::from_utf8_lossy(&head[..n]);
    text.lines().take(5).any(|l| l.contains("@generated") || l.contains("DO NOT EDIT"))
}

/// (path, previous path) per entry of `--name-status -z` output.
fn name_status(out: &str) -> Vec<(String, Option<String>)> {
    let mut fields = out.split('\0').filter(|f| !f.is_empty());
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let first = fields.next().unwrap_or_default().to_owned();
        // Renames and copies carry the old path then the new one.
        if status.starts_with('R') || status.starts_with('C') {
            files.push((fields.next().unwrap_or_default().to_owned(), Some(first)));
        } else {
            files.push((first, None));
        }
    }
    files
}

/// The patch cut into one block per file.
fn split_patch(patch: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = patch.match_indices("\ndiff --git ").map(|(i, _)| i + 1).collect();
    if patch.starts_with("diff --git ") {
        starts.insert(0, 0);
    }
    starts.iter().enumerate().map(|(i, &s)| &patch[s..starts.get(i + 1).copied().unwrap_or(patch.len())]).collect()
}

/// The Changes in one file's patch block. `earlier` holds the PR's Changes so far, so an ID
/// already taken gets a suffix.
fn parse_changes(file: &str, block: &str, earlier: &[Change]) -> Vec<Change> {
    let mut changes: Vec<Change> = Vec::new();
    let (mut old, mut new) = (0u64, 0u64);
    let mut current: Option<(Change, String)> = None;
    let mut in_hunk = false;
    let close = |current: &mut Option<(Change, String)>, changes: &mut Vec<Change>| {
        if let Some((mut change, text)) = current.take() {
            let hash = fnv1a(&format!("{file}\0{text}"));
            let id = format!("c{:010x}", hash >> 24);
            let taken = |id: &str| earlier.iter().chain(changes.iter()).any(|c| c.id == id);
            change.text.clone_from(&text);
            change.id = (1..).map(|n| if n == 1 { id.clone() } else { format!("{id}-{n}") }).find(|i| !taken(i)).unwrap();
            changes.push(change);
        }
    };
    for line in block.lines() {
        if let Some(header) = line.strip_prefix("@@ ") {
            close(&mut current, &mut changes);
            (old, new) = hunk_starts(header);
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        let kind = line.chars().next();
        match kind {
            Some('+') | Some('-') => {
                let (change, text) = current.get_or_insert_with(|| {
                    let c = Change { id: String::new(), file: file.into(), old_start: old, new_start: new, additions: 0, deletions: 0, text: String::new() };
                    (c, String::new())
                });
                text.push_str(line);
                text.push('\n');
                if kind == Some('+') {
                    change.additions += 1;
                    new += 1;
                } else {
                    change.deletions += 1;
                    old += 1;
                }
            }
            // "\ No newline at end of file" belongs to the line before it.
            Some('\\') => {}
            _ => {
                close(&mut current, &mut changes);
                old += 1;
                new += 1;
            }
        }
    }
    close(&mut current, &mut changes);
    changes
}

/// The first old and new line numbers of a hunk, from the text after "@@ ". A side with no
/// lines (`-0,0`) starts at line 1, where its first line would go.
fn hunk_starts(header: &str) -> (u64, u64) {
    let mut nums = header.split(' ').take(2).map(|r| {
        let n: u64 = r[1..].split(',').next().unwrap_or("1").parse().unwrap_or(1);
        n.max(1)
    });
    (nums.next().unwrap_or(1), nums.next().unwrap_or(1))
}

/// 64-bit FNV-1a: fixed for good, so Change IDs stay the same across app versions.
fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
