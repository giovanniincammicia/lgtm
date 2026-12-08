//! A GitHub-like remote for acme/web built with the real git, and an Inbox that lists its PRs.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use lgtm_core::App;
use serde_json::{Value, json};

use super::Harness;

/// Runs the real git for test setup (never through the app's PATH).
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A working repo at `work/acme/web` whose branches the test commits on, pushed to the bare
/// remote the app clones from.
pub struct Remote {
    pub work: PathBuf,
}

impl Remote {
    pub fn new(h: &Harness) -> Remote {
        let work = h.path("work/acme/web");
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q"]);
        let bare = h.path("remotes/acme/web.git");
        git(h.root.path(), &["init", "-q", "--bare", bare.to_str().unwrap()]);
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        Remote { work }
    }

    pub fn branch_from(&self, branch: &str, from: &str) {
        git(&self.work, &["checkout", "-q", "-B", branch, from]);
    }

    /// Writes `files` (path, contents; None deletes) and commits them on the current branch.
    pub fn commit(&self, files: &[(&str, Option<&str>)]) {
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
    pub fn push_pr(&self, number: u64, branch: &str) {
        git(&self.work, &["push", "-q", "-f", "origin", "--all"]);
        git(&self.work, &["push", "-q", "-f", "origin", &format!("{branch}:refs/pull/{number}/head")]);
    }
}

pub fn pr_node(n: u64, base: &str, head: &str) -> Value {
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

/// alice's Work Project holds acme/web, auto-review on, and her Inbox search returns `prs`
/// (number, base, head).
pub fn app_with_prs(h: &Harness, prs: &[(u64, &str, &str)]) -> App {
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
    app.set_repo_auto_review("acme/web", true).unwrap();
    app.poll_inbox().unwrap();
    app
}
