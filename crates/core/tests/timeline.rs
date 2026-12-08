//! The workspace's Run timeline: which Run the Review shows, earlier Runs viewed read-only
//! with the diff they reviewed, and a failed re-run that leaves the last good Review on screen.

mod support;

use lgtm_core::{App, RunState};
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, app_with_prs},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","supportedEffortLevels":["low","medium","high"]}]}}}
"#;

/// PR #7 on acme/web: `feature` edits b.rs and adds a.rs.
fn pr7() -> (Harness, Remote, App) {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("b.rs", Some("fn b() {}\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("b.rs", Some("fn b() { a(); }\n")), ("a.rs", Some("fn a() {}\n"))]);
    r.push_pr(7, "feature");
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.claude_transcript(INIT);
    let app = app_with_prs(&h, &[(7, "main", "feature")]);
    (h, r, app)
}

fn call(tool: &str, args: Value) -> Value {
    json!({ "call": tool, "args": args })
}

fn section(title: &str) -> Value {
    call("add_section", json!({"title": title, "kind": "logic", "explanation": "x", "impact": "green", "impact_reason": "x"}))
}

/// Runs a Review whose agent finalizes a whole Review titled `title`; returns the Run id.
fn complete(h: &Harness, app: &App, title: &str) -> i64 {
    let mut steps = vec![section(title), section("Other")];
    for c in app.pr_diff("PR_7").unwrap().changes {
        steps.push(call("explain_change", json!({"change_id": c.id, "section_id": "s1", "note": "n"})));
    }
    steps.push(call("set_impact", json!({"impact": "green", "reason": "x", "summary": "Adds a. Calls it."})));
    steps.push(call("submit_merge_confidence", json!({"score": 5, "reasons": ["ok"]})));
    steps.push(call("finalize", json!({})));
    h.claude_script(&Value::Array(steps));
    let run = app.run_review("PR_7", Some("opus"), None).unwrap();
    assert_eq!(app.run(run).unwrap().unwrap().state, RunState::Complete);
    run
}

#[test]
fn a_failed_rerun_leaves_the_last_complete_review_shown_and_its_partial_one_on_the_timeline() {
    let (h, _r, app) = pr7();
    assert!(app.runs("PR_7").unwrap().is_empty());
    let good = complete(&h, &app, "Good");

    h.claude_script(&json!([section("Partial")]));
    let failed = app.run_review("PR_7", Some("opus"), None).unwrap();

    let review = app.review("PR_7").unwrap().unwrap();
    assert_eq!((review.run.id, review.sections[0].title.as_str()), (good, "Good"));
    let timeline: Vec<(i64, RunState)> = app.runs("PR_7").unwrap().iter().map(|r| (r.id, r.state)).collect();
    assert_eq!(timeline, [(good, RunState::Complete), (failed, RunState::Incomplete)]);
    let partial = app.review_at("PR_7", failed).unwrap().unwrap();
    assert_eq!((partial.run.id, partial.sections[0].title.as_str()), (failed, "Partial"));
}

#[test]
fn an_earlier_run_shows_read_only_with_the_diff_it_reviewed() {
    let (h, r, app) = pr7();
    let first = complete(&h, &app, "First");
    let head = app.run(first).unwrap().unwrap().head_sha.unwrap();
    // A visit on the latest Review must not leak into the earlier one.
    r.commit(&[("c.rs", Some("fn c() {}\n"))]);
    r.push_pr(7, "feature");
    let second = complete(&h, &app, "Second");
    app.visit("PR_7", "s2").unwrap();

    assert_eq!(app.review("PR_7").unwrap().unwrap().run.id, second);
    let ids: Vec<i64> = app.runs("PR_7").unwrap().iter().map(|r| r.id).collect();
    assert_eq!(ids, [first, second]);

    let earlier = app.review_at("PR_7", first).unwrap().unwrap();
    assert_eq!((earlier.run.id, earlier.sections[0].title.as_str()), (first, "First"));
    assert_eq!(earlier.tour.page, "overview");

    let diff = app.run_diff("PR_7", first).unwrap();
    assert_eq!(diff.head, head);
    let files: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["a.rs", "b.rs"], "the Run's files in tree order, without the later push's c.rs");
    let now: Vec<String> = app.pr_diff("PR_7").unwrap().files.into_iter().map(|f| f.path).collect();
    assert_eq!(now, ["a.rs", "b.rs", "c.rs"]);
}

#[test]
fn a_run_of_another_pr_is_not_shown() {
    let (h, _r, app) = pr7();
    let run = complete(&h, &app, "Good");
    assert!(app.review_at("PR_8", run).unwrap().is_none());
    assert!(app.run_diff("PR_8", run).is_err());
    assert!(app.review_at("PR_7", run + 100).unwrap().is_none());
}
