//! A Review's lifecycle end: when its PR merges or closes, the next poll deletes everything
//! the app holds about it, and nothing of the user's own clone.

mod support;

use std::{fs, path::Path};

use lgtm_core::App;
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, app_with_prs, git, pr_node},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","supportedEffortLevels":["low","medium","high"]}]}}}
"#;
const HEAD: &str = "1111111111111111111111111111111111111111";

/// acme/web with PRs `numbers`, each a branch adding one file, in alice's Inbox.
fn setup(numbers: &[u64]) -> (Harness, App) {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("src/lib.rs", Some("fn a() {}\n"))]);
    for n in numbers {
        r.branch_from(&format!("pr{n}"), "main");
        r.commit(&[(&format!("src/pr{n}.rs"), Some("fn b() {}\n"))]);
        r.push_pr(*n, &format!("pr{n}"));
    }
    let empty = json!({ "data": { "node": { "body": "", "comments": { "nodes": [] }, "reviews": { "nodes": [] },
        "reviewThreads": { "nodes": [] } } } });
    h.gh_fixture("pr-context", "reviewThreads(first", &empty.to_string());
    h.claude_transcript(INIT);
    let prs: Vec<(u64, String)> = numbers.iter().map(|n| (*n, format!("pr{n}"))).collect();
    let prs: Vec<(u64, &str, &str)> = prs.iter().map(|(n, b)| (*n, "main", b.as_str())).collect();
    let app = app_with_prs(&h, &prs);
    (h, app)
}

/// A Review of PR `n` with a Run and a Finding, and a file marked viewed.
fn review(h: &Harness, app: &App, n: u64) {
    let id = format!("PR_{n}");
    app.pr_diff(&id).unwrap();
    let finding = json!({"kind": "problem", "severity": "should_fix", "anchor": {"file": format!("src/pr{n}.rs")},
        "category": "correctness", "confidence": 0.8, "title": "t", "why": "w", "evidence": "e"});
    h.claude_script(&json!([{ "call": "add_finding", "args": finding }, { "call": "finalize", "args": {} }]));
    app.run_review(&id, Some("opus"), Some("medium")).unwrap();
    assert_eq!(app.review(&id).unwrap().expect("a Review").findings.len(), 1);
    app.set_viewed(&id, HEAD, "src/lib.rs", true).unwrap();
}

/// The next poll's search returns only `open`; the node lookup answers `reply`.
fn next_poll(h: &Harness, open: &[u64], reply: Value) {
    let nodes: Vec<Value> = open.iter().map(|n| pr_node(*n, "main", &format!("pr{n}"))).collect();
    let page = json!({ "data": { "search": { "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    h.gh_fixture("closed", "nodes(ids:", &reply.to_string());
}

fn worktree(h: &Harness, n: u64) -> std::path::PathBuf {
    h.cache_dir().join(format!("worktrees/acme/web/{n}"))
}

fn refs(repo: &Path) -> String {
    git(repo, &["for-each-ref", "--format=%(refname) %(objectname)"])
}

fn lookups(h: &Harness) -> Vec<String> {
    h.calls("gh").into_iter().filter(|c| c.contains("nodes(ids:")).collect()
}

#[test]
fn a_merged_pr_is_deleted_completely_and_the_users_clone_keeps_everything_else() {
    let (h, app) = setup(&[7]);
    // The user's own clone, linked, with a branch and a worktree of their own.
    let clone = h.path("home/Projects/web");
    git(h.root.path(), &["clone", "-q", h.path("remotes/acme/web.git").to_str().unwrap(), clone.to_str().unwrap()]);
    git(&clone, &["remote", "set-url", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &clone).unwrap();
    git(&clone, &["remote", "set-url", "origin", h.path("remotes/acme/web.git").to_str().unwrap()]);
    git(&clone, &["branch", "mine"]);
    let own = h.path("home/Projects/web-mine");
    git(&clone, &["worktree", "add", "-q", own.to_str().unwrap(), "mine"]);
    review(&h, &app, 7);
    let users_refs: Vec<String> = refs(&clone).lines().filter(|l| !l.starts_with("refs/lgtm/")).map(str::to_owned).collect();
    assert!(refs(&clone).contains("refs/lgtm/7/"), "the Run's refs live in the clone");
    assert!(worktree(&h, 7).is_dir());

    next_poll(&h, &[], json!({ "data": { "nodes": [ { "id": "PR_7", "state": "MERGED", "merged": true, "closed": true } ] } }));
    app.poll_inbox().unwrap();

    assert!(app.review("PR_7").unwrap().is_none());
    assert!(app.set_viewed("PR_7", HEAD, "src/lib.rs", true).is_err(), "the PR itself is gone");
    assert!(!worktree(&h, 7).exists());
    assert_eq!(refs(&clone).lines().collect::<Vec<_>>(), users_refs, "only refs/lgtm/7 went");
    let worktrees = git(&clone, &["worktree", "list", "--porcelain"]);
    assert!(worktrees.contains("web-mine") && !worktrees.contains(&*h.cache_dir().to_string_lossy()), "{worktrees}");
    assert!(own.join("src/lib.rs").exists());
    assert_eq!(lookups(&h).len(), 1);
    assert!(lookups(&h)[0].contains("ids[]=PR_7"));
    assert_eq!(h.gh_writes(), Vec::<String>::new());
}

#[test]
fn closed_and_vanished_prs_are_deleted_and_open_ones_kept_after_one_lookup() {
    let (h, app) = setup(&[7, 8, 9, 10]);
    for n in [7, 8, 9] {
        review(&h, &app, n);
    }

    // 10 is still in the Inbox; 9 left it but is open; 8 is gone (gh exits 1 with NOT_FOUND).
    next_poll(&h, &[10], json!({
        "data": { "nodes": [ { "id": "PR_7", "state": "CLOSED", "merged": false, "closed": true }, null,
                             { "id": "PR_9", "state": "OPEN", "merged": false, "closed": false } ] },
        "errors": [ { "type": "NOT_FOUND", "path": ["nodes", 1], "message": "Could not resolve to a node with the global id of 'PR_8'" } ]
    }));
    fs::write(h.path("fixtures/gh/closed.err"), "gh: Could not resolve to a node\n").unwrap();
    app.poll_inbox().unwrap();

    for n in [7, 8] {
        assert!(app.review(&format!("PR_{n}")).unwrap().is_none(), "PR {n}");
        assert!(!worktree(&h, n).exists(), "PR {n}");
    }
    assert!(app.review("PR_9").unwrap().is_some());
    assert!(worktree(&h, 9).is_dir());
    let cache = h.cache_dir().join("clones/acme/web");
    let left: Vec<String> = refs(&cache).lines().filter_map(|l| l.strip_prefix("refs/lgtm/")).map(|l| l[..1].to_owned()).collect();
    assert!(left.iter().all(|n| n == "9") && !left.is_empty(), "{left:?}");
    let calls = lookups(&h);
    assert_eq!(calls.len(), 1, "one batched query for the account");
    for id in ["PR_7", "PR_8", "PR_9"] {
        assert!(calls[0].contains(&format!("ids[]={id}")), "{}", calls[0]);
    }
    assert!(!calls[0].contains("PR_10"));
}

#[test]
fn a_merged_pr_s_running_run_is_stopped_and_its_queued_run_dropped() {
    let (h, app) = setup(&[7, 8]);
    h.claude_script(&json!([{ "sleep": 60 }]));
    let running = app.queue_review("PR_7", None, None).unwrap();
    let started = std::time::Instant::now();

    std::thread::scope(|s| {
        let worker = s.spawn(|| app.run_next());
        // Until its agent is up.
        while !h.claude_spawns().iter().any(|s| s.cwd.ends_with("worktrees/acme/web/7")) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let queued = app.queue_auto_review("PR_8").unwrap();
        next_poll(&h, &[], json!({ "data": { "nodes": [
            { "id": "PR_7", "state": "MERGED", "merged": true, "closed": true },
            { "id": "PR_8", "state": "CLOSED", "merged": false, "closed": true } ] } }));
        app.poll_inbox().unwrap();
        assert_eq!(worker.join().unwrap(), Ok(Some(running)), "the Run ends cleanly");
        assert_eq!(app.run(queued).unwrap(), None);
    });

    assert!(started.elapsed() < std::time::Duration::from_secs(15), "{:?}", started.elapsed());
    assert_eq!(app.run(running).unwrap(), None);
    assert_eq!(app.run_next().unwrap(), None);
    assert!(!worktree(&h, 7).exists());
}
