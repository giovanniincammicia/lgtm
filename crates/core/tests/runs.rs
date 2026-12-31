mod support;

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use lgtm_core::{App, EndedAs, ReviewEnd, RowState, RunState};
use serde_json::json;
use support::{
    Harness, alive, wait_for,
    remote::{Remote, app_with_prs},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","supportedEffortLevels":["low","medium","high"]}]}}}
"#;

fn three_prs() -> (Harness, App) {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("README.md", Some("hi\n"))]);
    for n in [7, 8, 9] {
        r.branch_from(&format!("b{n}"), "main");
        r.commit(&[(&format!("f{n}.rs") as &str, Some("fn f() {}\n"))]);
        r.push_pr(n, &format!("b{n}"));
    }
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.claude_transcript(INIT);
    h.claude_script(&json!([]));
    let app = app_with_prs(&h, &[(7, "main", "b7"), (8, "main", "b8"), (9, "main", "b9")]);
    (h, app)
}

fn agent_starts(h: &Harness) -> Vec<String> {
    h.claude_spawns()
        .iter()
        .filter(|s| s.cwd.to_string_lossy().contains("worktrees"))
        .map(|s| s.cwd.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn row(app: &App, pr: &str) -> Option<RowState> {
    let inbox = app.inbox().unwrap();
    let pr = inbox.projects.iter().flat_map(|p| &p.groups).flat_map(|g| &g.prs).find(|p| p.id == pr).unwrap().clone();
    pr.review.map(|r| r.state)
}

fn until_running(app: &App, pr: &str) {
    let start = Instant::now();
    // The row says Running a moment before `stop_run` and `shutdown` can reach the Run; `busy` closes the gap.
    while row(app, pr) != Some(RowState::Running) || !app.busy() {
        assert!(start.elapsed() < Duration::from_secs(20), "never started: {:?}", row(app, pr));
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ends `work_queue` also when a test fails, or its thread scope would wait forever.
struct Quit<'a>(&'a App);

impl Drop for Quit<'_> {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn drain(app: &App) {
    while app.run_next().unwrap().is_some() {}
}

#[test]
fn runs_go_one_at_a_time_oldest_first_and_a_manual_review_jumps_ahead() {
    let (h, app) = three_prs();
    app.queue_auto_review("PR_7").unwrap();
    app.queue_auto_review("PR_8").unwrap();
    app.queue_review("PR_9", None, None).unwrap();
    assert_eq!(row(&app, "PR_8"), Some(RowState::Queued));

    drain(&app);

    assert_eq!(agent_starts(&h), ["9", "7", "8"]);
    assert_eq!(row(&app, "PR_8"), Some(RowState::Reviewed));
}

#[test]
fn reviewing_a_queued_pr_moves_it_ahead_instead_of_queueing_it_twice() {
    let (h, app) = three_prs();
    app.queue_auto_review("PR_7").unwrap();
    let late = app.queue_auto_review("PR_8").unwrap();

    assert_eq!(app.queue_review("PR_8", None, None).unwrap(), late);
    drain(&app);

    assert_eq!(agent_starts(&h), ["8", "7"]);
}

#[test]
fn a_queued_run_can_be_cancelled_and_the_pr_reads_not_reviewed_again() {
    let (h, app) = three_prs();
    let run = app.queue_review("PR_7", None, None).unwrap();

    app.cancel_run(run).unwrap();

    assert_eq!(row(&app, "PR_7"), None);
    assert_eq!(app.run_next().unwrap(), None);
    assert!(agent_starts(&h).is_empty());
}

#[test]
fn a_pr_whose_review_was_deleted_is_not_queued_automatically_again() {
    let (_h, app) = three_prs();
    app.queue_review("PR_7", None, None).unwrap();
    drain(&app);
    app.delete_review("PR_7").unwrap();

    assert!(app.queue_auto_review("PR_7").is_err());
    assert_eq!(row(&app, "PR_7"), None);
    app.queue_review("PR_7", None, None).unwrap();
    assert_eq!(row(&app, "PR_7"), Some(RowState::Queued));
}

#[test]
fn queued_runs_survive_a_restart() {
    let (h, app) = three_prs();
    app.queue_auto_review("PR_7").unwrap();
    app.queue_auto_review("PR_8").unwrap();
    drop(app);

    let app = h.app();

    assert_eq!(row(&app, "PR_7"), Some(RowState::Queued));
    drain(&app);
    assert_eq!(agent_starts(&h), ["7", "8"]);
}

#[test]
fn stop_ends_a_running_run_incomplete_with_its_partial_review_kept() {
    let (h, app) = three_prs();
    h.claude_script(&json!([
        { "call": "add_section", "args": { "title": "Part", "kind": "logic", "explanation": "x.", "impact": "green", "impact_reason": "y." } },
        { "sleep": 60 }
    ]));
    let run = app.queue_review("PR_7", None, None).unwrap();
    let started = Instant::now();

    std::thread::scope(|s| {
        s.spawn(|| app.run_next().unwrap());
        until_running(&app, "PR_7");
        assert!(app.busy());
        // The section call lands before the sleep; give it a moment.
        while h.mcp_replies().is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
        app.stop_run(run).unwrap();
    });

    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    assert!(!app.busy());
    let review = app.review("PR_7").unwrap().unwrap();
    assert_eq!(review.run.state, RunState::Incomplete);
    assert_eq!(review.run.error.as_deref(), Some("Stopped"));
    assert_eq!(review.sections.len(), 1);
}

#[test]
fn stopping_a_run_kills_its_agent_and_everything_the_agent_started() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    let pid_file = h.path("grandchild.pid");
    // Only the Run's agent (it runs in the PR's worktree) starts a long-lived grandchild.
    h.claude_grandchild("worktrees", false);
    let run = app.queue_review("PR_7", None, None).unwrap();

    std::thread::scope(|s| {
        s.spawn(|| app.run_next().unwrap());
        until_running(&app, "PR_7");
        let pid = wait_for(|| std::fs::read_to_string(&pid_file).ok()?.trim().parse::<u32>().ok());
        assert!(alive(pid));
        app.stop_run(run).unwrap();
        wait_for(|| (!alive(pid)).then_some(()));
    });
}

#[test]
fn a_run_past_its_timeout_is_interrupted_and_the_queue_moves_on() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    // A fraction of a minute so the test is quick; the setting is in minutes.
    app.set_setting("run_timeout_minutes", "0.05").unwrap();
    let stuck = app.queue_review("PR_7", None, None).unwrap();
    app.queue_auto_review("PR_8").unwrap();
    let started = Instant::now();

    app.run_next().unwrap();

    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    let run = app.run(stuck).unwrap().unwrap();
    assert_eq!(run.state, RunState::Interrupted);
    assert!(run.error.unwrap().contains("timed out"));
    assert_eq!(row(&app, "PR_8"), Some(RowState::Queued));
}

#[test]
fn quitting_interrupts_the_running_run_and_keeps_the_rest_queued() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    let running = app.queue_review("PR_7", None, None).unwrap();
    app.queue_auto_review("PR_8").unwrap();

    std::thread::scope(|s| {
        let _quit = Quit(&app);
        s.spawn(|| app.work_queue(&|| {}, &|_| {}));
        until_running(&app, "PR_7");
    });

    assert_eq!(app.run(running).unwrap().unwrap().state, RunState::Interrupted);
    let app = h.app();
    assert_eq!(row(&app, "PR_8"), Some(RowState::Queued));
}

#[test]
fn a_run_still_running_at_launch_is_interrupted_and_never_resumed() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    let run = app.queue_review("PR_7", None, None).unwrap();

    std::thread::scope(|s| {
        s.spawn(|| app.run_next().unwrap());
        until_running(&app, "PR_7");
        // The next launch, as after a crash: the old process never got to end the Run.
        let next = h.app();
        let recovered = next.run(run).unwrap().unwrap();
        assert_eq!(recovered.state, RunState::Interrupted);
        assert!(recovered.ended_at.is_some());
        assert_eq!(next.run_next().unwrap(), None);
        assert_eq!(row(&next, "PR_7"), None);
        app.shutdown();
    });
    assert_eq!(app.run(run).unwrap().unwrap().state, RunState::Interrupted);
}

#[test]
fn stale_worktree_locks_are_cleared_at_launch() {
    let (h, app) = three_prs();
    app.pr_diff("PR_7").unwrap();
    let worktree = h.cache_dir().join("worktrees/acme/web/7");
    let git_dir = support::remote::git(&worktree, &["rev-parse", "--absolute-git-dir"]);
    std::fs::write(std::path::Path::new(&git_dir).join("index.lock"), "").unwrap();
    assert!(app.pr_diff("PR_7").is_err(), "a left-over lock blocks the checkout");
    drop(app);

    let app = h.app();

    app.pr_diff("PR_7").unwrap();
}

#[test]
fn a_reviewed_row_carries_the_impact_and_its_reason() {
    let (h, app) = three_prs();
    h.claude_script(&json!([
        { "call": "set_impact", "args": { "impact": "amber", "reason": "Touches start-up.", "summary": "Adds f." } },
        { "call": "submit_merge_confidence", "args": { "score": 3, "reasons": ["Small."] } }
    ]));
    app.queue_review("PR_7", None, None).unwrap();
    drain(&app);

    let inbox = app.inbox().unwrap();
    let pr = inbox.projects.iter().flat_map(|p| &p.groups).flat_map(|g| &g.prs).find(|p| p.id == "PR_7").unwrap();
    let review = pr.review.as_ref().unwrap();
    assert_eq!(review.state, RowState::Reviewed);
    assert_eq!((review.impact.as_deref(), review.impact_reason.as_deref()), (Some("amber"), Some("Touches start-up.")));
}

/// The Reviews `app` reports as ended while the queue works and `during` runs.
fn ends(app: &App, during: impl FnOnce(&mpsc::Receiver<ReviewEnd>)) -> Vec<(u64, EndedAs)> {
    let (tx, rx) = mpsc::channel();
    let (seen, all) = mpsc::channel();
    std::thread::scope(|s| {
        let _quit = Quit(app);
        s.spawn(move || {
            app.work_queue(&|| {}, &|end| {
                seen.send((end.pr.number, end.outcome)).unwrap();
                tx.send(end).unwrap();
            })
        });
        during(&rx);
    });
    all.iter().collect()
}

fn next_end(rx: &mpsc::Receiver<ReviewEnd>) -> ReviewEnd {
    rx.recv_timeout(Duration::from_secs(20)).expect("no Review ended")
}

#[test]
fn a_finished_review_is_reported_as_done_with_its_pr() {
    let (h, app) = three_prs();
    let change = app.pr_diff("PR_7").unwrap().changes.remove(0).id;
    let section = |title| json!({ "title": title, "kind": "logic", "explanation": "x.", "impact": "green", "impact_reason": "y." });
    h.claude_script(&json!([
        { "call": "add_section", "args": section("One") },
        { "call": "add_section", "args": section("Two") },
        { "call": "explain_change", "args": { "change_id": change, "section_id": "s1", "note": "Adds f." } },
        { "call": "set_impact", "args": { "impact": "green", "reason": "Small.", "summary": "Adds f." } },
        { "call": "submit_merge_confidence", "args": { "score": 5, "reasons": ["Small."] } },
        { "call": "finalize", "args": {} }
    ]));
    app.queue_review("PR_7", None, None).unwrap();

    let seen = ends(&app, |rx| {
        let end = next_end(rx);
        assert_eq!((end.pr.id.as_str(), end.pr.repository.name_with_owner.as_str()), ("PR_7", "acme/web"));
    });

    assert_eq!(seen, [(7, EndedAs::Done)]);
}

#[test]
fn a_review_that_ends_early_is_incomplete_when_it_kept_something_and_failed_when_not() {
    let (h, app) = three_prs();
    app.queue_review("PR_7", None, None).unwrap();

    let seen = ends(&app, |rx| {
        next_end(rx);
        h.claude_script(&json!([
            { "call": "add_section", "args": { "title": "Part", "kind": "logic", "explanation": "x.", "impact": "green", "impact_reason": "y." } }
        ]));
        app.queue_review("PR_8", None, None).unwrap();
        next_end(rx);
        h.claude_script(&json!([{ "sleep": 60 }]));
        app.set_setting("run_timeout_minutes", "0.02").unwrap();
        app.queue_review("PR_9", None, None).unwrap();
        next_end(rx);
    });

    assert_eq!(seen, [(7, EndedAs::Failed), (8, EndedAs::Incomplete), (9, EndedAs::Failed)]);
}

#[test]
fn a_review_the_user_stopped_or_cancelled_or_that_quitting_cut_off_is_not_reported() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    let stopped = app.queue_review("PR_7", None, None).unwrap();
    let cancelled = app.queue_review("PR_8", None, None).unwrap();

    let seen = ends(&app, |_| {
        until_running(&app, "PR_7");
        app.cancel_run(cancelled).unwrap();
        app.stop_run(stopped).unwrap();
        app.queue_review("PR_9", None, None).unwrap();
        until_running(&app, "PR_9");
    });

    assert_eq!(seen, []);
}

#[test]
fn a_review_an_earlier_launch_left_running_is_not_reported() {
    let (h, app) = three_prs();
    h.claude_script(&json!([{ "sleep": 60 }]));
    app.queue_review("PR_7", None, None).unwrap();

    std::thread::scope(|s| {
        s.spawn(|| app.run_next().unwrap());
        until_running(&app, "PR_7");
        // A launch clears git's lock files, which breaks a worktree the first App is still making.
        wait_for(|| (agent_starts(&h) == ["7"]).then_some(()));
        let next = h.app();
        next.queue_review("PR_8", None, None).unwrap();
        let seen = ends(&next, |_| until_running(&next, "PR_8"));
        assert_eq!(seen, []);
        app.shutdown();
    });
}
