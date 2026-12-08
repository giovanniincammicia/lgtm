mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use lgtm_core::{App, Noise, PrDiff};
use serde_json::{Value, json};
use support::Harness;

/// Runs the real git for test setup (never through the app's PATH).
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A GitHub-like repo for acme/web: a working repo at `work/acme/web` whose branches the test
/// commits on, pushed to the bare remote the app clones from.
struct Remote {
    work: PathBuf,
    bare: PathBuf,
}

impl Remote {
    fn new(h: &Harness) -> Remote {
        let work = h.path("work/acme/web");
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q"]);
        let bare = h.path("remotes/acme/web.git");
        git(h.root.path(), &["init", "-q", "--bare", bare.to_str().unwrap()]);
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        Remote { work, bare }
    }

    fn checkout(&self, branch: &str) {
        git(&self.work, &["checkout", "-q", branch]);
    }

    fn branch_from(&self, branch: &str, from: &str) {
        git(&self.work, &["checkout", "-q", "-B", branch, from]);
    }

    /// Writes `files` (path, contents; None deletes) and commits them on the current branch.
    fn commit(&self, files: &[(&str, Option<&str>)]) {
        for (path, contents) in files {
            let p = self.work.join(path);
            match contents {
                Some(c) => {
                    fs::create_dir_all(p.parent().unwrap()).unwrap();
                    fs::write(&p, c).unwrap();
                }
                None => fs::remove_file(&p).unwrap(),
            }
        }
        git(&self.work, &["add", "-A"]);
        git(&self.work, &["commit", "-qm", "change"]);
    }

    /// Pushes every branch, and `branch` as PR `number`'s `refs/pull/<n>/head` like GitHub does.
    fn push_pr(&self, number: u64, branch: &str) {
        git(&self.work, &["push", "-q", "-f", "origin", "--all"]);
        git(&self.work, &["push", "-q", "-f", "origin", &format!("{branch}:refs/pull/{number}/head")]);
    }

    fn push(&self) {
        git(&self.work, &["push", "-q", "-f", "origin", "--all"]);
    }
}

fn pr_node(n: u64, base: &str, head: &str) -> Value {
    json!({
        "id": format!("PR_{n}"), "number": n, "title": format!("PR {n}"),
        "url": format!("https://github.com/acme/web/pull/{n}"),
        "isDraft": false, "updatedAt": "2026-10-18T08:00:00Z", "viewerDidAuthor": false,
        "repository": { "nameWithOwner": "acme/web" }, "author": { "login": "carol" },
        "headRefOid": "abc", "baseRefName": base, "headRefName": head, "isCrossRepository": false,
        "additions": 1, "deletions": 0, "changedFiles": 1, "mergeable": "MERGEABLE", "reviewDecision": null,
        "statusCheckRollup": null, "reviewRequests": { "nodes": [] }, "viewerLatestReview": null,
        "closingIssuesReferences": { "nodes": [] }, "stack": null, "stackEntry": null,
        "baseRef": { "associatedPullRequests": { "nodes": [] } }
    })
}

/// alice's Work Project holds acme/web, and her Inbox search returns `prs` (number, base, head).
fn app_with_prs(h: &Harness, prs: &[(u64, &str, &str)]) -> App {
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let nodes: Vec<Value> = prs.iter().map(|(n, b, hd)| pr_node(*n, b, hd)).collect();
    let page = json!({ "data": { "search": {
        "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.poll_inbox().unwrap();
    app
}

/// (path, additions, deletions) per file shown.
fn files(d: &PrDiff) -> Vec<(&str, u64, u64)> {
    d.files.iter().map(|f| (f.path.as_str(), f.additions, f.deletions)).collect()
}

#[test]
fn opening_a_pr_diffs_its_head_against_the_merge_base() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("src/app.rs", Some("fn main() {}\n")), ("README.md", Some("hi\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("src/app.rs", Some("fn main() {\n    run();\n}\n"))]);
    r.push_pr(7, "feature");
    // main moves on after the branch point; that is not part of the PR.
    r.checkout("main");
    r.commit(&[("README.md", Some("hello\n"))]);
    r.push();
    let app = app_with_prs(&h, &[(7, "main", "feature")]);

    let d = app.pr_diff("PR_7").unwrap();

    assert_eq!(files(&d), [("src/app.rs", 3, 1)]);
    assert!(d.patch.contains("+    run();"), "{}", d.patch);
    assert!(!d.patch.contains("README"));
    assert_eq!((d.additions, d.deletions), (3, 1));
    assert_eq!(d.head, git(&r.bare, &["rev-parse", "refs/pull/7/head"]));
    assert!(h.gh_writes().is_empty());
}

#[test]
fn lockfiles_generated_and_vendored_files_are_stripped() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[
        (".gitattributes", Some("api/schema.json linguist-generated\nvendor/ours/** -linguist-vendored\n")),
        ("src/lib.rs", Some("pub fn a() {}\n")),
    ]);
    r.branch_from("feature", "main");
    r.commit(&[
        ("src/lib.rs", Some("pub fn a() {}\npub fn b() {}\n")),
        ("Cargo.lock", Some("lock\n")),
        ("web/pnpm-lock.yaml", Some("lock\n")),
        ("web/package-lock.json", Some("{}\n")),
        ("go.sum", Some("sum\n")),
        ("vendor/lib/x.go", Some("package x\n")),
        ("web/node_modules/z/index.js", Some("z\n")),
        ("vendor/ours/patched.go", Some("package ours\n")),
        ("api/schema.json", Some("{}\n")),
        ("gen/api.pb.go", Some("package gen\n")),
        ("web/app.min.js", Some("x\n")),
        ("src/table.rs", Some("// @generated by tablegen. Do not edit.\nconst T: u8 = 1;\n")),
        ("tools/gen.go", Some("// Code generated by stringer. DO NOT EDIT.\npackage tools\n")),
    ]);
    r.push_pr(5, "feature");
    let app = app_with_prs(&h, &[(5, "main", "feature")]);

    let d = app.pr_diff("PR_5").unwrap();

    assert_eq!(files(&d), [("src/lib.rs", 1, 0), ("vendor/ours/patched.go", 1, 0)]);
    assert_eq!((d.additions, d.deletions), (2, 0));
    assert!(!d.patch.contains("lock") && !d.patch.contains("schema.json"), "{}", d.patch);
    let mut stripped: Vec<(&str, Noise)> = d.stripped.iter().map(|s| (s.path.as_str(), s.reason)).collect();
    stripped.sort();
    assert_eq!(
        stripped,
        [
            ("Cargo.lock", Noise::Lockfile),
            ("api/schema.json", Noise::Generated),
            ("gen/api.pb.go", Noise::Generated),
            ("go.sum", Noise::Lockfile),
            ("src/table.rs", Noise::Generated),
            ("tools/gen.go", Noise::Generated),
            ("vendor/lib/x.go", Noise::Vendored),
            ("web/app.min.js", Noise::Generated),
            ("web/node_modules/z/index.js", Noise::Vendored),
            ("web/package-lock.json", Noise::Lockfile),
            ("web/pnpm-lock.yaml", Noise::Lockfile),
        ]
    );
    assert!(d.changes.iter().all(|c| c.file == "src/lib.rs" || c.file == "vendor/ours/patched.go"));
}

fn lines(f: impl Fn(u32) -> String, extra: &str) -> String {
    (1..=20).map(|i| f(i) + "\n").collect::<String>() + extra
}

/// (file, old start, new start, additions, deletions) per Change.
fn changes(d: &PrDiff) -> Vec<(&str, u64, u64, u64, u64)> {
    d.changes.iter().map(|c| (c.file.as_str(), c.old_start, c.new_start, c.additions, c.deletions)).collect()
}

#[test]
fn the_change_manifest_cuts_the_diff_into_blocks_of_adjacent_changed_lines_with_stable_ids() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("f.txt", Some(&lines(|i| format!("l{i}"), ""))), ("dup.txt", Some("a\nk\na\n"))]);
    r.branch_from("feature", "main");
    let edited = |i: u32| if [2, 4, 15].contains(&i) { format!("L{i}") } else { format!("l{i}") };
    r.commit(&[("f.txt", Some(&lines(edited, "l21\n"))), ("dup.txt", Some("z\nk\nz\n"))]);
    r.push_pr(6, "feature");
    let app = app_with_prs(&h, &[(6, "main", "feature")]);

    let d = app.pr_diff("PR_6").unwrap();

    assert_eq!(
        changes(&d),
        [
            ("dup.txt", 1, 1, 1, 1),
            ("dup.txt", 3, 3, 1, 1),
            ("f.txt", 2, 2, 1, 1),
            ("f.txt", 4, 4, 1, 1),
            ("f.txt", 15, 15, 1, 1),
            ("f.txt", 21, 21, 1, 0),
        ]
    );
    assert_eq!(files(&d), [("dup.txt", 2, 2), ("f.txt", 4, 3)]);
    let ids: Vec<&str> = d.changes.iter().map(|c| c.id.as_str()).collect();
    let unique: std::collections::HashSet<&&str> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
    assert_eq!(app.pr_diff("PR_6").unwrap().changes, d.changes, "rebuilding gives the same IDs");

    // A push that adds a line on top shifts every block down; untouched blocks keep their IDs.
    r.commit(&[("f.txt", Some(&("top\n".to_owned() + &lines(edited, "l21\n"))))]);
    r.push_pr(6, "feature");
    let after = app.pr_diff("PR_6").unwrap();

    assert_eq!(
        changes(&after)[2..],
        [
            ("f.txt", 1, 1, 1, 0),
            ("f.txt", 2, 3, 1, 1),
            ("f.txt", 4, 5, 1, 1),
            ("f.txt", 15, 16, 1, 1),
            ("f.txt", 21, 22, 1, 0),
        ]
    );
    let after_ids: Vec<&str> = after.changes.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(after_ids[..2], ids[..2]);
    assert_eq!(after_ids[3..], ids[2..]);
    assert!(!ids.contains(&after_ids[2]));
}

#[test]
fn whole_files_on_either_side_are_served_for_context_expansion() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("f.txt", Some("one\ntwo\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("f.txt", Some("one\n2\n")), ("new.txt", Some("new\n"))]);
    r.push_pr(9, "feature");
    let app = app_with_prs(&h, &[(9, "main", "feature")]);
    let d = app.pr_diff("PR_9").unwrap();

    assert_eq!(app.pr_file("PR_9", &d.base, "f.txt").unwrap().as_deref(), Some("one\ntwo\n"));
    assert_eq!(app.pr_file("PR_9", &d.head, "f.txt").unwrap().as_deref(), Some("one\n2\n"));
    assert_eq!(app.pr_file("PR_9", &d.base, "new.txt").unwrap(), None);
    assert!(app.pr_file("PR_9", "--output=x", "f.txt").is_err());
}

#[test]
fn a_stacked_pr_diffs_against_its_parent_branch() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("a.txt", Some("a\n"))]);
    r.branch_from("parent", "main");
    r.commit(&[("b.txt", Some("b\n"))]);
    r.push_pr(1, "parent");
    r.branch_from("child", "parent");
    r.commit(&[("c.txt", Some("c\n"))]);
    r.push_pr(2, "child");
    let app = app_with_prs(&h, &[(1, "main", "parent"), (2, "parent", "child")]);

    assert_eq!(files(&app.pr_diff("PR_2").unwrap()), [("c.txt", 1, 0)]);
    assert_eq!(files(&app.pr_diff("PR_1").unwrap()), [("b.txt", 1, 0)]);
}

/// Branches, remote-tracking refs, HEAD, FETCH_HEAD, index and working tree of a clone.
fn clone_state(dir: &Path) -> String {
    let refs = git(dir, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads", "refs/remotes", "refs/tags"]);
    let fetch_head = fs::read_to_string(dir.join(".git/FETCH_HEAD")).unwrap_or_default();
    let status = git(dir, &["status", "--porcelain=v1", "--untracked-files=all"]);
    let staged = git(dir, &["diff", "--cached"]);
    let unstaged = git(dir, &["diff"]);
    format!("{refs}\n{}\n{fetch_head}\n{status}\n{staged}\n{unstaged}", git(dir, &["rev-parse", "HEAD"]))
}

#[test]
fn a_linked_clone_only_gains_lgtm_refs_and_a_worktree() {
    let h = Harness::new();
    h.install_fake("git");
    let r = Remote::new(&h);
    r.commit(&[("a.txt", Some("a\n")), ("b.txt", Some("b\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("a.txt", Some("a2\n"))]);
    r.push_pr(3, "feature");
    // My clone: on its own branch, with staged, unstaged and untracked work.
    let mine = h.home().join("Projects/web");
    git(h.root.path(), &["clone", "-q", r.bare.to_str().unwrap(), mine.to_str().unwrap()]);
    git(&mine, &["checkout", "-q", "-b", "my-work"]);
    fs::write(mine.join("a.txt"), "staged\n").unwrap();
    git(&mine, &["add", "a.txt"]);
    fs::write(mine.join("b.txt"), "unstaged\n").unwrap();
    fs::write(mine.join("new.txt"), "untracked\n").unwrap();
    // main moves on, so my origin/main is now behind.
    r.checkout("main");
    r.commit(&[("later.txt", Some("x\n"))]);
    r.push();
    let app = app_with_prs(&h, &[(3, "main", "feature")]);
    // Linking checks origin is acme/web, so point it there and back.
    git(&mine, &["remote", "set-url", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &mine).unwrap();
    git(&mine, &["remote", "set-url", "origin", r.bare.to_str().unwrap()]);
    let before = clone_state(&mine);

    let d = app.pr_diff("PR_3").unwrap();

    assert_eq!(files(&d), [("a.txt", 1, 1)]);
    assert_eq!(clone_state(&mine), before);
    let ours = git(&mine, &["for-each-ref", "--format=%(refname)", "refs/lgtm"]);
    assert_eq!(ours, "refs/lgtm/3/base\nrefs/lgtm/3/head");
    let worktree = h.cache_dir().join("worktrees/acme/web/3");
    assert_eq!(fs::read_to_string(worktree.join("a.txt")).unwrap(), "a2\n");
    assert!(!h.cache_dir().join("clones").exists(), "a linked repo needs no cache clone");
    let prefix = h.git_prefix();
    for call in h.calls("git") {
        assert!(call.starts_with(&prefix), "{call}");
    }
}

#[test]
fn reopening_a_pr_after_a_push_moves_its_worktree_to_the_new_head() {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("a.txt", Some("a\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("a.txt", Some("a2\n"))]);
    r.push_pr(4, "feature");
    let app = app_with_prs(&h, &[(4, "main", "feature")]);
    app.pr_diff("PR_4").unwrap();

    r.commit(&[("b.txt", Some("b\n"))]);
    r.push_pr(4, "feature");
    let d = app.pr_diff("PR_4").unwrap();

    assert_eq!(files(&d), [("a.txt", 1, 1), ("b.txt", 1, 0)]);
    let worktree = h.cache_dir().join("worktrees/acme/web/4");
    assert_eq!(fs::read_to_string(worktree.join("b.txt")).unwrap(), "b\n");

    // A cleared cache takes the worktree's repo with it; the next open builds both again.
    app.clear_cache().unwrap();
    assert_eq!(files(&app.pr_diff("PR_4").unwrap()), [("a.txt", 1, 1), ("b.txt", 1, 0)]);
}
