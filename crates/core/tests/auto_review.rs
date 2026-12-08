//! Auto-review: a Run is queued when a PR first shows up in Needs my review or Mine
//! (non-draft), or a draft turns ready; never for PRs from before the repo was first seen,
//! never for a repo switched off, and paused while the 5-hour window is past the guard.

mod support;

use chrono::Duration;
use lgtm_core::{App, RowState};
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, app_with_prs, pr_node},
};

/// Fake `gh`'s Inbox search returns `nodes` from now on.
fn search(h: &Harness, nodes: &[Value]) {
    let page = json!({ "data": { "search": {
        "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
}

/// PR `n` on acme/web with `extra` fields over the defaults (someone else's, nothing asked of alice).
fn pr(n: u64, extra: Value) -> Value {
    let mut node = pr_node(n, "main", &format!("b{n}"));
    node.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    node
}

fn requested() -> Value {
    json!({ "reviewRequests": { "nodes": [{ "requestedReviewer": { "__typename": "User", "login": "alice" } }] } })
}

/// Polls again a minute later.
fn poll_later(h: &Harness, app: &App) {
    *h.now.lock().unwrap() += Duration::minutes(1);
    app.poll_inbox().unwrap();
}

fn state(app: &App, n: u64) -> Option<RowState> {
    app.review_state(&format!("PR_{n}")).unwrap().map(|r| r.state)
}

#[test]
fn a_pr_first_needing_my_review_or_mine_and_ready_is_queued_and_a_draft_once_it_turns_ready() {
    let h = Harness::new();
    let app = app_with_prs(&h, &[(1, "main", "b1")]);

    search(&h, &[
        pr(1, json!({})),
        pr(2, requested()),
        pr(3, json!({ "viewerDidAuthor": true })),
        pr(4, json!({ "viewerDidAuthor": true, "isDraft": true })),
        pr(5, json!({})),
    ]);
    poll_later(&h, &app);

    assert_eq!(state(&app, 2), Some(RowState::Queued));
    assert_eq!(state(&app, 3), Some(RowState::Queued));
    assert_eq!(state(&app, 4), None, "a draft waits");
    assert_eq!(state(&app, 5), None, "nothing asked of me");

    search(&h, &[pr(4, json!({ "viewerDidAuthor": true })), pr(5, requested())]);
    poll_later(&h, &app);

    assert_eq!(state(&app, 4), Some(RowState::Queued));
    assert_eq!(state(&app, 5), Some(RowState::Queued));
}

#[test]
fn a_review_requested_only_from_my_team_waits_until_i_am_asked_by_name() {
    let h = Harness::new();
    let app = app_with_prs(&h, &[(1, "main", "b1")]);
    let team = json!({ "__typename": "Team", "slug": "backend" });
    let asks = |reviewers: Value| json!({ "reviewRequests": { "nodes": [{ "requestedReviewer": reviewers }] } });

    // The fake answers every search with these, the review-requested one included: the team is alice's.
    search(&h, &[pr(1, json!({})), pr(2, asks(team))]);
    poll_later(&h, &app);
    assert_eq!(state(&app, 2), None, "a team request alone spends none of my usage");

    search(&h, &[pr(1, json!({})), pr(2, requested())]);
    poll_later(&h, &app);
    assert_eq!(state(&app, 2), Some(RowState::Queued));
}

#[test]
fn prs_already_open_when_their_repo_is_first_seen_are_never_auto_reviewed() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    search(&h, &[pr(1, requested())]);
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.set_repo_auto_review("acme/web", true).unwrap();

    // The app's first poll, a while after the repo was linked.
    poll_later(&h, &app);
    assert_eq!(state(&app, 1), None);

    // acme/api first shows up with a PR already waiting on me.
    let mut on_api = pr(2, requested());
    on_api["repository"] = json!({ "nameWithOwner": "acme/api" });
    search(&h, &[pr(1, requested()), on_api.clone()]);
    poll_later(&h, &app);
    assert_eq!(state(&app, 2), None);

    // Later polls leave them alone; a PR opened since is reviewed.
    search(&h, &[pr(1, requested()), on_api, pr(3, json!({ "viewerDidAuthor": true }))]);
    poll_later(&h, &app);
    assert_eq!((state(&app, 1), state(&app, 2)), (None, None));
    assert_eq!(state(&app, 3), Some(RowState::Queued));
}

#[test]
fn a_pr_whose_review_i_deleted_is_not_auto_reviewed() {
    let h = Harness::new();
    let app = app_with_prs(&h, &[(1, "main", "b1")]);
    search(&h, &[pr(1, json!({})), pr(2, json!({}))]);
    poll_later(&h, &app);
    let run = app.queue_review("PR_2", None, None).unwrap();
    app.cancel_run(run).unwrap();
    app.delete_review("PR_2").unwrap();

    search(&h, &[pr(1, json!({})), pr(2, requested())]);
    poll_later(&h, &app);

    assert_eq!(state(&app, 2), None);
}

/// PRs 7, 8 and 9 on acme/web, each a one-file change, whose Runs' agent reports the 5-hour
/// window at `utilization`, resetting in an hour.
fn three_prs(utilization: f64) -> (Harness, App) {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("README.md", Some("hi\n"))]);
    for n in [7, 8, 9] {
        r.branch_from(&format!("b{n}"), "main");
        r.commit(&[(&format!("f{n}.rs") as &str, Some("fn f() {}\n"))]);
        r.push_pr(n, &format!("b{n}"));
    }
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    let resets = (*h.now.lock().unwrap() + Duration::hours(1)).timestamp();
    let init = json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "initialize",
        "response": { "models": [{ "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus", "supportedEffortLevels": ["medium"] }] } } });
    let limit = json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "allowed",
        "unifiedWindows": { "five_hour": { "utilization": utilization, "resetsAt": resets } } } });
    h.claude_transcript(&format!("{init}\n"));
    h.claude_script(&json!([{ "emit": limit }]));
    let app = app_with_prs(&h, &[(7, "main", "b7"), (8, "main", "b8"), (9, "main", "b9")]);
    (h, app)
}

#[test]
fn auto_review_pauses_above_the_guard_until_the_window_resets_while_manual_runs_go_through() {
    let (h, app) = three_prs(0.7);
    assert_eq!(app.subscription_guard().unwrap(), 50);
    app.queue_review("PR_7", None, None).unwrap();
    app.run_next().unwrap().unwrap();

    app.queue_auto_review("PR_8").unwrap();
    assert_eq!(app.run_next().unwrap(), None, "paused at 70%");
    let manual = app.queue_review("PR_9", None, None).unwrap();
    assert_eq!(app.run_next().unwrap(), Some(manual));
    assert_eq!(state(&app, 8), Some(RowState::Queued));
    let resets = (*h.now.lock().unwrap() + Duration::hours(1)).timestamp();
    let waiting = |n: u64| app.review_state(&format!("PR_{n}")).unwrap().unwrap().waiting_until;
    assert_eq!(waiting(8), Some(resets), "the row says it waits on the guard, and until when");

    app.queue_review("PR_8", None, None).unwrap();
    assert_eq!(waiting(8), None, "Review now makes it manual");
    assert!(app.run_next().unwrap().is_some(), "and it goes through the guard");
    assert_eq!(state(&app, 8), Some(RowState::Reviewed));

    app.queue_auto_review("PR_8").unwrap();
    *h.now.lock().unwrap() += Duration::minutes(61);
    assert!(app.run_next().unwrap().is_some(), "the window reset");
    assert_eq!(state(&app, 8), Some(RowState::Reviewed));
}

#[test]
fn the_guard_is_a_setting() {
    let (_h, app) = three_prs(0.7);
    app.queue_review("PR_7", None, None).unwrap();
    app.run_next().unwrap().unwrap();
    app.queue_auto_review("PR_8").unwrap();
    assert!(app.set_subscription_guard(0).is_err());

    app.set_subscription_guard(80).unwrap();

    assert_eq!(app.subscription_guard().unwrap(), 80);
    assert!(app.run_next().unwrap().is_some());
}

#[test]
fn a_repo_switched_off_is_left_alone() {
    let h = Harness::new();
    let app = app_with_prs(&h, &[(1, "main", "b1")]);
    app.set_repo_auto_review("acme/web", false).unwrap();
    assert!(!app.repos().unwrap()[0].auto_review);

    search(&h, &[pr(1, json!({})), pr(2, requested())]);
    poll_later(&h, &app);
    assert_eq!(state(&app, 2), None);

    app.set_repo_auto_review("acme/web", true).unwrap();
    search(&h, &[pr(1, json!({})), pr(2, requested()), pr(3, requested())]);
    poll_later(&h, &app);
    assert_eq!(state(&app, 2), None, "PR 2 had its one look while the repo was off");
    assert_eq!(state(&app, 3), Some(RowState::Queued));
}
