//! Stale: a Review whose PR (or Stack parent) got new pushes since its Run, which never
//! re-runs on its own; and viewed marks, which clear when a Run reviews a new head.

mod support;

use lgtm_core::{App, RowReview};
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, git, pr_node},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","supportedEffortLevels":["low","medium","high"]}]}}}
"#;

/// PR #6 (`parent` on main) and PR #7 (`feature` on `parent`), a chain Stack on acme/web.
fn stack() -> (Harness, Remote, App) {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("a.rs", Some("fn a() {}\n"))]);
    r.branch_from("parent", "main");
    r.commit(&[("p.rs", Some("fn p() {}\n"))]);
    r.branch_from("feature", "parent");
    r.commit(&[("f.rs", Some("fn f() {}\n"))]);
    r.push_pr(6, "parent");
    r.push_pr(7, "feature");
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.claude_transcript(INIT);
    h.claude_script(&json!([]));
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    poll(&h, &r, &app);
    (h, r, app)
}

/// Polls the Inbox, whose data carries each branch's current head as the remote has it.
fn poll(h: &Harness, r: &Remote, app: &App) {
    let head = |b: &str| git(&r.work, &["rev-parse", b]);
    let mut parent = pr_node(6, "main", "parent");
    parent["headRefOid"] = json!(head("parent"));
    let mut child = pr_node(7, "parent", "feature");
    child["headRefOid"] = json!(head("feature"));
    child["baseRef"] = json!({ "associatedPullRequests": { "nodes": [{
        "id": "PR_6", "number": 6, "url": "https://github.com/acme/web/pull/6", "headRefOid": head("parent")
    }] } });
    let nodes: Vec<Value> = vec![parent, child];
    let page = json!({ "data": { "search": {
        "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    app.poll_inbox().unwrap();
}

/// The review state PR `id`'s Inbox row shows.
fn row(app: &App, id: &str) -> RowReview {
    let inbox = app.inbox().unwrap();
    let pr = inbox.projects.iter().flat_map(|p| &p.groups).flat_map(|g| &g.prs).find(|p| p.id == id).unwrap();
    let review = pr.review.clone().unwrap();
    assert_eq!(app.review_state(id).unwrap().as_ref(), Some(&review), "the workspace reads what the row reads");
    review
}

fn push(r: &Remote, branch: &str, file: &str) {
    r.branch_from(branch, branch);
    r.commit(&[(file, Some("fn x() {}\n"))]);
    r.push_pr(if branch == "parent" { 6 } else { 7 }, branch);
}

#[test]
fn new_pushes_make_the_review_stale_until_a_rerun() {
    let (h, r, app) = stack();
    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert!(!row(&app, "PR_7").stale);

    push(&r, "feature", "g.rs");
    poll(&h, &r, &app);
    let stale = row(&app, "PR_7");
    assert!(stale.stale);
    assert_eq!(stale.stale_parent, None);
    assert_eq!(app.runs("PR_7").unwrap().len(), 1, "a push never starts a Run on its own");

    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert!(!row(&app, "PR_7").stale);
}

#[test]
fn a_stack_child_is_stale_when_its_parent_gets_new_pushes() {
    let (h, r, app) = stack();
    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert_eq!(row(&app, "PR_7").stale_parent, None);

    push(&r, "parent", "q.rs");
    poll(&h, &r, &app);
    let stale = row(&app, "PR_7");
    assert!(!stale.stale, "the child's own head did not move");
    assert_eq!(stale.stale_parent, Some(6));

    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert_eq!(row(&app, "PR_7").stale_parent, None);
}

#[test]
fn viewed_marks_clear_when_a_run_reviews_a_new_head() {
    let (h, r, app) = stack();
    let first = app.run_review("PR_7", Some("opus"), None).unwrap();
    let old = app.run(first).unwrap().unwrap().head_sha.unwrap();
    app.set_viewed("PR_7", &old, "f.rs", true).unwrap();

    push(&r, "feature", "g.rs");
    poll(&h, &r, &app);
    // The Stale Review still shows the head it reviewed, marks and all.
    assert_eq!(app.viewed_files("PR_7", &old).unwrap(), ["f.rs"]);

    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert!(app.viewed_files("PR_7", &old).unwrap().is_empty());
}

#[test]
fn a_rerun_of_the_same_head_keeps_viewed_marks() {
    let (_h, _r, app) = stack();
    let first = app.run_review("PR_7", Some("opus"), None).unwrap();
    let head = app.run(first).unwrap().unwrap().head_sha.unwrap();
    app.set_viewed("PR_7", &head, "f.rs", true).unwrap();
    app.run_review("PR_7", Some("opus"), None).unwrap();
    assert_eq!(app.viewed_files("PR_7", &head).unwrap(), ["f.rs"]);
}
