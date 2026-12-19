mod support;

use lgtm_core::{App, DraftComment, DraftEdit, PostDraft};
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, git, pr_node},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus"}]}}}
"#;

const REVIEW_URL: &str = "https://github.com/acme/web/pull/7#pullrequestreview-1";

struct Pr7 {
    h: Harness,
    app: App,
    head: String,
}

fn lib(first: &str, last: &str) -> String {
    let middle: String = (1..=20).map(|i| format!("fn f{i}() {{}}\n")).collect();
    format!("{first}\n{middle}{last}\n")
}

fn call(tool: &str, args: Value) -> Value {
    json!({ "call": tool, "args": args })
}

fn finding(extra: Value) -> Value {
    let mut args = json!({"kind": "problem", "severity": "should_fix", "anchor": {"file": "src/lib.rs", "side": "new",
        "start_line": 1, "end_line": 1}, "category": "correctness", "confidence": 0.9, "title": "t", "why": "w", "evidence": "e"});
    for (k, v) in extra.as_object().unwrap() {
        match v {
            Value::Null => args.as_object_mut().unwrap().remove(k),
            v => args.as_object_mut().unwrap().insert(k.clone(), v.clone()),
        };
    }
    call("add_finding", args)
}

fn poll(h: &Harness, app: &App, author: &str, head: &str) {
    let mut node = pr_node(7, "main", "feature");
    node["headRefOid"] = json!(head);
    node["author"] = json!({ "login": author });
    let page = json!({ "data": { "search": {
        "issueCount": 1, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [node]
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    app.poll_inbox().unwrap();
}

fn pr7(author: &str) -> Pr7 {
    pr7_with(author, vec![])
}

fn pr7_with(author: &str, extra: Vec<Value>) -> Pr7 {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("src/lib.rs", Some(&lib("fn start() {}", "fn end() {}")))]);
    r.branch_from("feature", "main");
    r.commit(&[("src/lib.rs", Some(&lib("fn start() { begin(); }", "fn end() { finish(); }")))]);
    r.push_pr(7, "feature");
    let head = git(&r.work, &["rev-parse", "feature"]);
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.gh_fixture("pending", "states: [PENDING]", r#"{"data":{"node":{"reviews":{"nodes":[]}}}}"#);
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    h.claude_transcript(INIT);
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    poll(&h, &app, author, &head);

    let changes: Vec<String> = app.pr_diff("PR_7").unwrap().changes.into_iter().map(|c| c.id).collect();
    let mut steps = vec![call("add_section", json!({"title": "Hooks", "kind": "logic", "explanation": "x",
        "impact": "amber", "impact_reason": "y"}))];
    for id in &changes {
        steps.push(call("explain_change", json!({"change_id": id, "section_id": "s1", "note": "n"})));
    }
    steps.extend([
        call("set_impact", json!({"impact": "amber", "reason": "y", "summary": "The AI summary."})),
        finding(json!({"severity": "must_fix", "title": "Hook runs twice", "why": "begin() is also called by main."})),
        finding(json!({"kind": "improvement", "severity": null, "title": "Name the hook",
            "why": "finish is vague.", "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 21, "end_line": 22}})),
        finding(json!({"title": "Ignore me"})),
        finding(json!({"title": "Whole file", "anchor": {"file": "src/lib.rs"}, "proposed_code": "fn start() {}"})),
    ]);
    steps.extend(extra);
    steps.extend([
        call("submit_merge_confidence", json!({"score": 2, "reasons": ["r"]})),
        call("finalize", json!({})),
    ]);
    h.claude_script(&Value::Array(steps));
    app.run_review("PR_7", Some("opus"), None).unwrap();
    let review = app.review("PR_7").unwrap().unwrap();
    let ignored = review.findings.iter().find(|f| f.title == "Ignore me").unwrap().id;
    app.ignore_finding(ignored).unwrap();
    Pr7 { h, app, head }
}

impl Pr7 {
    fn finding(&self, title: &str) -> i64 {
        self.app.review("PR_7").unwrap().unwrap().findings.iter().find(|f| f.title == title).unwrap().id
    }

    fn github_accepts(&self) {
        let add = json!({ "data": { "addPullRequestReview": { "pullRequestReview": { "id": "PRR_1", "url": REVIEW_URL,
            "comments": { "nodes": [
                { "id": "C_1", "url": "https://github.com/acme/web/pull/7#discussion_r1", "path": "src/lib.rs" },
                { "id": "C_2", "url": "https://github.com/acme/web/pull/7#discussion_r2", "path": "src/lib.rs" }
            ] } } } } });
        self.h.gh_fixture("post-add", "addPullRequestReview(", &add.to_string());
        let thread = json!({ "data": { "addPullRequestReviewThread": { "thread": { "id": "T_3",
            "comments": { "nodes": [{ "id": "C_3", "url": "https://github.com/acme/web/pull/7#discussion_r3" }] } } } } });
        self.h.gh_fixture("post-thread", "addPullRequestReviewThread(", &thread.to_string());
        let submit = json!({ "data": { "submitPullRequestReview": { "pullRequestReview": { "id": "PRR_1", "url": REVIEW_URL } } } });
        self.h.gh_fixture("post-submit", "submitPullRequestReview(", &submit.to_string());
    }

    fn writes(&self) -> Vec<Value> {
        self.h
            .gh_writes()
            .iter()
            .map(|w| serde_json::from_str(w.split_once(" --input - ").expect("writes go through --input").1).unwrap())
            .collect()
    }

    fn edit(&self, d: &PostDraft, verdict: &str, body: &str) -> PostDraft {
        let comments = d.comments.iter().map(|c| (c.finding, c.text.clone(), c.ticked)).collect();
        self.app.save_post_draft(d.id, &DraftEdit { verdict: verdict.into(), body: body.into(), comments }).unwrap();
        self.app.post_draft("PR_7").unwrap()
    }
}

/// (path, side, start line, line, ticked).
type Line<'a> = (&'a str, Option<&'a str>, Option<i64>, Option<i64>, bool);

fn lines(d: &PostDraft) -> Vec<Line<'_>> {
    d.comments.iter().map(|c: &DraftComment| (c.path.as_str(), c.side.as_deref(), c.start_line, c.line, c.ticked)).collect()
}

#[test]
fn the_preview_ticks_every_open_unposted_finding_and_presets_request_changes() {
    let p = pr7("carol");

    let d = p.app.post_draft("PR_7").unwrap();

    assert_eq!(d.account, "alice", "the Project's account posts");
    assert_eq!(d.commit, p.head, "pinned to the reviewed commit");
    assert_eq!(d.verdict, "REQUEST_CHANGES", "a Must fix is open");
    assert!(!d.own_pr);
    assert!(!d.head_moved && d.new_commits.is_none(), "the head has not moved");
    assert_eq!(d.body, "", "the AI summary is never put in the body");
    assert_eq!(lines(&d), [
        ("src/lib.rs", Some("RIGHT"), None, Some(1), true),
        ("src/lib.rs", None, None, None, true),
        ("src/lib.rs", Some("RIGHT"), Some(21), Some(22), true),
    ]);
    assert_eq!(d.comments[0].text, "**Hook runs twice**\n\n_Must fix · 90% confidence_\n\nbegin() is also called by main.");
    assert!(p.h.gh_writes().is_empty(), "opening the preview writes nothing");
}

#[test]
fn a_line_outside_the_diff_hunks_goes_as_a_file_comment_naming_its_lines() {
    // The hunks cover new lines 1–4 and 19–22; 10–11 is in no hunk, so GitHub can't resolve it.
    let p = pr7_with("carol", vec![finding(json!({"title": "Far away",
        "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 10, "end_line": 11}}))]);

    let d = p.app.post_draft("PR_7").unwrap();

    let c = d.comments.iter().find(|c| c.title == "Far away").unwrap();
    assert_eq!((c.side.as_deref(), c.start_line, c.line), (None, None, None));
    assert!(c.text.starts_with("_new lines 10–11_\n\n**Far away**"), "{}", c.text);
    assert_eq!(d.comments.iter().filter(|c| c.line.is_some()).count(), 2, "only the two in-hunk comments go inline");
}

#[test]
fn on_my_own_pr_only_comment_is_allowed() {
    let p = pr7("alice");
    let d = p.app.post_draft("PR_7").unwrap();
    assert!(d.own_pr);
    assert_eq!(d.verdict, "COMMENT");
    let comments = d.comments.iter().map(|c| (c.finding, c.text.clone(), c.ticked)).collect();
    let err = p.app.save_post_draft(d.id, &DraftEdit { verdict: "APPROVE".into(), body: "ok".into(), comments });
    assert!(err.unwrap_err().contains("own"), "Approve is refused on my own PR");
}

#[test]
fn drafts_keep_edited_text_ticks_verdict_and_body_across_a_restart() {
    let p = pr7("carol");
    let d = p.app.post_draft("PR_7").unwrap();
    let mut comments: Vec<(i64, String, bool)> = d.comments.iter().map(|c| (c.finding, c.text.clone(), c.ticked)).collect();
    comments[0].1 = "Runs twice: see main.rs.".into();
    comments[1].2 = false;
    p.app.save_post_draft(d.id, &DraftEdit { verdict: "COMMENT".into(), body: "Looks close.".into(), comments }).unwrap();

    drop(p.app);
    let app = p.h.app();
    let d2 = app.post_draft("PR_7").unwrap();
    assert_eq!(d2.id, d.id);
    assert_eq!((d2.verdict.as_str(), d2.body.as_str()), ("COMMENT", "Looks close."));
    assert_eq!(d2.comments[0].text, "Runs twice: see main.rs.");
    assert!(d2.comments[0].ticked && !d2.comments[1].ticked);
}

#[test]
fn post_sends_one_pending_review_pinned_to_the_reviewed_commit_then_submits_it_as_the_project_account() {
    let p = pr7("carol");
    p.github_accepts();
    let d = p.app.post_draft("PR_7").unwrap();
    let mut comments: Vec<(i64, String, bool)> = d.comments.iter().map(|c| (c.finding, c.text.clone(), c.ticked)).collect();
    let name = d.comments.iter().position(|c| c.title == "Name the hook").unwrap();
    comments[name].1 = "Call it `finish_hooks`.".into();
    p.app
        .save_post_draft(d.id, &DraftEdit { verdict: "REQUEST_CHANGES".into(), body: "Two things.".into(), comments })
        .unwrap();

    let posted = p.app.post_review(d.id).unwrap();

    assert_eq!(posted, REVIEW_URL);
    let calls = p.h.calls("gh");
    let pending = calls.iter().position(|c| c.contains("states: [PENDING]")).expect("pending-review query");
    let add = calls.iter().position(|c| c.contains("addPullRequestReview(")).unwrap();
    assert!(pending < add, "the pending-review check comes first");
    let w = p.writes();
    assert_eq!(w.len(), 3, "create, file-level thread, then submit");
    let add = &w[0]["variables"];
    assert_eq!(add["pr"], "PR_7");
    assert_eq!(add["sha"], p.head.as_str());
    assert!(add.get("event").is_none() && add.get("body").is_none(), "created pending");
    assert_eq!(add["threads"], json!([
        { "path": "src/lib.rs", "side": "RIGHT", "line": 1, "body": "**Hook runs twice**\n\n_Must fix · 90% confidence_\n\nbegin() is also called by main." },
        { "path": "src/lib.rs", "side": "RIGHT", "startLine": 21, "startSide": "RIGHT", "line": 22, "body": "Call it `finish_hooks`." }
    ]));
    assert!(!w[0]["query"].as_str().unwrap().contains("event"));
    assert_eq!(w[2]["variables"], json!({ "review": "PRR_1", "event": "REQUEST_CHANGES", "body": "Two things." }));
    let tokens = p.h.gh_tokens();
    for (call, token) in calls.iter().zip(&tokens) {
        if call.contains("mutation") {
            assert_eq!(token, "gho_alice");
        }
    }
    assert!(!p.h.gh_writes().concat().contains("The AI summary."));
}

#[test]
fn posted_findings_get_a_badge_and_leave_later_previews_until_it_is_removed() {
    let p = pr7("carol");
    p.github_accepts();
    let d = p.app.post_draft("PR_7").unwrap();
    p.edit(&d, "COMMENT", "Notes.");
    p.app.post_review(d.id).unwrap();

    let review = p.app.review("PR_7").unwrap().unwrap();
    let hook = review.findings.iter().find(|f| f.title == "Hook runs twice").unwrap();
    let badge = hook.posted.as_ref().expect("Posted badge");
    assert_eq!(badge.id, "C_1");
    assert_eq!(badge.url, "https://github.com/acme/web/pull/7#discussion_r1");
    assert_eq!(badge.commit, p.head);

    let next = p.app.post_draft("PR_7").unwrap();
    assert_eq!(next.body, "", "the posted draft is gone");
    assert!(next.comments.is_empty(), "posted Findings are left out: {:?}", lines(&next));
    assert_eq!(next.verdict, "COMMENT", "the posted Must fix no longer presets Request changes");

    p.app.remove_posted_badge(p.finding("Hook runs twice")).unwrap();
    assert_eq!(p.app.post_draft("PR_7").unwrap().comments.len(), 1, "back in once its badge is removed");
}

#[test]
fn nothing_posts_without_a_stored_draft() {
    let p = pr7("carol");
    p.github_accepts();
    assert!(p.app.post_review(12345).is_err());
    assert!(p.h.gh_writes().is_empty());
}

#[test]
fn an_empty_body_is_blocked_for_comment_and_request_changes_with_nothing_ticked() {
    let p = pr7("carol");
    p.github_accepts();
    let mut d = p.app.post_draft("PR_7").unwrap();
    d.comments.iter_mut().for_each(|c| c.ticked = false);
    for verdict in ["COMMENT", "REQUEST_CHANGES"] {
        p.edit(&d, verdict, "  ");
        let err = p.app.post_review(d.id).unwrap_err();
        assert!(err.contains("body"), "{err}");
    }
    assert!(!p.h.calls("gh").iter().any(|c| c.contains("states: [PENDING]")), "blocked before GitHub is asked anything");
    assert!(p.h.gh_writes().is_empty());
    p.edit(&d, "APPROVE", "");
    p.app.post_review(d.id).unwrap();
}

#[test]
fn ticked_comments_stand_in_for_an_empty_body() {
    let p = pr7("carol");
    p.github_accepts();
    let d = p.edit(&p.app.post_draft("PR_7").unwrap(), "REQUEST_CHANGES", "");
    p.app.post_review(d.id).unwrap();
}

#[test]
fn a_low_confidence_finding_is_ticked_in_the_post_draft_and_included_in_markdown_and_comments() {
    let p = pr7_with("carol", vec![finding(json!({"confidence": 0.3, "title": "Unsure"}))]);
    let unsure = p.finding("Unsure");

    let d = p.app.post_draft("PR_7").unwrap();
    let c = d.comments.iter().find(|c| c.finding == unsure).expect("in the post draft");
    assert!(c.ticked);
    assert_eq!(c.text, "**Unsure**\n\n_Should fix · 30% confidence_\n\nw");

    assert!(p.app.review_markdown("PR_7", None).unwrap().contains("### Unsure\n\n_Should fix · 30% confidence_"));
    assert!(p.app.comment_draft("PR_7", None).unwrap().findings.contains(&unsure));
    assert!(p.app.comment_draft("PR_7", Some(unsure)).unwrap().body.starts_with("### Unsure"));
}

#[test]
fn a_pending_review_of_mine_on_the_pr_blocks_posting_and_is_left_alone() {
    let p = pr7("carol");
    p.github_accepts();
    p.h.gh_fixture("pending", "states: [PENDING]",
        r#"{"data":{"node":{"reviews":{"nodes":[{"id":"PRR_9","createdAt":"2026-10-17T10:00:00Z"}]}}}}"#);
    let d = p.app.post_draft("PR_7").unwrap();
    p.edit(&d, "COMMENT", "Notes.");

    let err = p.app.post_review(d.id).unwrap_err();

    assert!(err.contains("pending review"), "{err}");
    assert!(p.h.gh_writes().is_empty(), "nothing created, nothing deleted");
    assert_eq!(p.app.post_draft("PR_7").unwrap().id, d.id, "the draft stays");
}

#[test]
fn a_failed_post_keeps_the_draft_and_shows_github_s_error_as_is() {
    let p = pr7("carol");
    p.h.gh_fixture_err("post-add", "addPullRequestReview(", "GraphQL: Line could not be resolved (addPullRequestReview)");
    let d = p.edit(&p.app.post_draft("PR_7").unwrap(), "COMMENT", "Notes.");

    let err = p.app.post_review(d.id).unwrap_err();

    assert!(err.contains("Line could not be resolved"), "{err}");
    let log = std::fs::read_to_string(p.h.log_dir().join("2026-10-18.log")).unwrap();
    assert!(log.contains("refused: GraphQL: Line could not be resolved") && log.contains("src/lib.rs:21-22 RIGHT"), "{log}");
    let again = p.app.post_draft("PR_7").unwrap();
    assert_eq!((again.id, again.body.as_str(), again.comments.len()), (d.id, "Notes.", 3));
    assert!(p.app.review("PR_7").unwrap().unwrap().findings.iter().all(|f| f.posted.is_none()));
}

#[test]
fn a_head_that_moved_since_the_run_is_counted_and_the_post_stays_on_the_reviewed_commit() {
    let p = pr7("carol");
    p.github_accepts();
    let new_head = "9999999999999999999999999999999999999999";
    poll(&p.h, &p.app, "carol", new_head);
    p.h.gh_fixture("compare", &format!("compare/{}...{new_head}", p.head), "3\n");

    let d = p.app.post_draft("PR_7").unwrap();
    assert!(d.head_moved);
    assert_eq!(d.new_commits, Some(3));
    assert_eq!(d.commit, p.head);

    p.edit(&d, "COMMENT", "Notes.");
    p.app.post_review(d.id).unwrap();
    assert_eq!(p.writes()[0]["variables"]["sha"], p.head.as_str());
}

#[test]
fn a_whole_file_finding_posts_as_one_file_level_thread_between_create_and_submit() {
    let p = pr7("carol");
    p.github_accepts();
    let d = p.edit(&p.app.post_draft("PR_7").unwrap(), "COMMENT", "Notes.");

    p.app.post_review(d.id).unwrap();

    let w = p.writes();
    let names: Vec<&str> = w.iter().map(|w| w["query"].as_str().unwrap()).collect();
    assert!(names[0].contains("addPullRequestReview(") && names[2].contains("submitPullRequestReview("));
    assert!(names[1].contains("addPullRequestReviewThread(") && names[1].contains("subjectType: FILE"));
    assert_eq!(w[1]["variables"], json!({ "review": "PRR_1", "path": "src/lib.rs", "body": "**Whole file**\n\n_Should fix · 90% confidence_\n\nw\n\n```\nfn start() {}\n```" }));
    assert_eq!(w[0]["variables"]["threads"].as_array().unwrap().len(), 2, "the file-level one is not an inline thread");
    let review = p.app.review("PR_7").unwrap().unwrap();
    let whole = review.findings.iter().find(|f| f.title == "Whole file").unwrap();
    assert_eq!(whole.posted.as_ref().unwrap().url, "https://github.com/acme/web/pull/7#discussion_r3");
}

#[test]
fn proposed_code_is_a_suggestion_only_when_it_replaces_the_anchored_lines() {
    let code = "fn start() { begin_once(); }";
    let p = pr7_with("carol", vec![
        finding(json!({"title": "On new lines", "why": "w", "proposed_code": code})),
        finding(json!({"title": "On old lines", "why": "w", "proposed_code": code,
            "anchor": {"file": "src/lib.rs", "side": "old", "start_line": 1, "end_line": 1}})),
        finding(json!({"title": "On the file", "why": "w", "proposed_code": code, "anchor": {"file": "src/lib.rs"}})),
        // The PR changed lines 1 and 22 only: line 2 is untouched, 21–22 reaches past the Change.
        finding(json!({"title": "On unchanged lines", "why": "w", "proposed_code": code,
            "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 2, "end_line": 2}})),
        finding(json!({"title": "Past the Change", "why": "w", "proposed_code": code,
            "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 21, "end_line": 22}})),
        finding(json!({"title": "On the last Change", "why": "w", "proposed_code": code,
            "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 22, "end_line": 22}})),
    ]);

    let d = p.app.post_draft("PR_7").unwrap();

    let text = |t: &str| d.comments.iter().find(|c| c.title == t).unwrap().text.clone();
    let suggestion = |t: &str| format!("**{t}**\n\n_Should fix · 90% confidence_\n\nw\n\n```suggestion\n{code}\n```");
    let plain = |t: &str| format!("**{t}**\n\n_Should fix · 90% confidence_\n\nw\n\n```\n{code}\n```");
    assert_eq!(text("On new lines"), suggestion("On new lines"));
    assert_eq!(text("On the last Change"), suggestion("On the last Change"));
    for t in ["On old lines", "On the file", "On unchanged lines", "Past the Change"] {
        assert_eq!(text(t), plain(t), "{t}");
    }
}

#[test]
fn a_post_failing_after_the_create_reports_the_pending_review_and_only_an_explicit_click_deletes_it() {
    for (step, matches) in [("post-thread", "addPullRequestReviewThread("), ("post-submit", "submitPullRequestReview(")] {
        let p = pr7("carol");
        p.github_accepts();
        p.h.gh_fixture_err(step, matches, "GraphQL: Something went wrong (step)");
        let d = p.edit(&p.app.post_draft("PR_7").unwrap(), "COMMENT", "Notes.");
        assert_eq!(d.pending_review, None);

        let err = p.app.post_review(d.id).unwrap_err();

        assert!(err.contains("GraphQL: Something went wrong (step)"), "{step}: {err}");
        let kept = p.app.post_draft("PR_7").unwrap();
        assert_eq!((kept.id, kept.body.as_str(), kept.comments.len()), (d.id, "Notes.", 3), "{step}: the draft stays");
        assert_eq!(kept.pending_review.as_deref(), Some("PRR_1"), "{step}: the half-made review is reported");
        assert!(!p.h.gh_writes().concat().contains("deletePullRequestReview"), "{step}: never deleted silently");
        assert!(p.app.review("PR_7").unwrap().unwrap().findings.iter().all(|f| f.posted.is_none()));

        // GitHub now lists it as the account's pending review: posting again is blocked.
        p.h.gh_fixture("pending", "states: [PENDING]",
            r#"{"data":{"node":{"reviews":{"nodes":[{"id":"PRR_1","createdAt":"2026-10-18T10:00:00Z"}]}}}}"#);
        let writes = p.h.gh_writes().len();
        let err = p.app.post_review(d.id).unwrap_err();
        assert!(err.contains("Delete pending review"), "{step}: {err}");
        assert_eq!(p.h.gh_writes().len(), writes);

        p.h.gh_fixture("post-delete", "deletePullRequestReview(",
            r#"{"data":{"deletePullRequestReview":{"pullRequestReview":{"id":"PRR_1"}}}}"#);
        p.app.delete_pending_review(d.id).unwrap();
        let w = p.writes();
        let delete = w.last().unwrap();
        assert!(delete["query"].as_str().unwrap().contains("deletePullRequestReview("));
        assert_eq!(delete["variables"], json!({ "review": "PRR_1" }));
        assert_eq!(p.app.post_draft("PR_7").unwrap().pending_review, None);
    }
}

fn blob(p: &Pr7) -> String {
    format!("https://github.com/acme/web/blob/{}/src/lib.rs", p.head)
}

fn findings_markdown(p: &Pr7) -> String {
    let b = blob(p);
    format!(
        "### Hook runs twice\n\n_Must fix · 90% confidence_ · [src/lib.rs:1]({b}#L1)\n\nbegin() is also called by main.\n\n\
         ### Whole file\n\n_Should fix · 90% confidence_ · [src/lib.rs]({b})\n\nw\n\n```\nfn start() {{}}\n```\n\n\
         ### Name the hook\n\n_Improvement · 90% confidence_ · [src/lib.rs:21-22]({b}#L21-L22)\n\nfinish is vague.\n"
    )
}

#[test]
fn copy_markdown_gives_the_summary_and_each_open_finding_or_just_one_finding() {
    let p = pr7("carol");

    let all = p.app.review_markdown("PR_7", None).unwrap();
    assert_eq!(all, format!("The AI summary.\n\n{}", findings_markdown(&p)));

    let one = p.app.review_markdown("PR_7", Some(p.finding("Name the hook"))).unwrap();
    assert_eq!(one, format!("### Name the hook\n\n_Improvement · 90% confidence_ · [src/lib.rs:21-22]({}#L21-L22)\n\nfinish is vague.\n", blob(&p)));
    assert!(p.h.gh_writes().is_empty(), "copying writes nothing");
}

const COMMENT_URL: &str = "https://github.com/acme/web/pull/7#issuecomment-1";

impl Pr7 {
    fn github_accepts_comment(&self) {
        let add = json!({ "data": { "addComment": { "commentEdge": { "node": { "id": "IC_1", "url": COMMENT_URL } } } } });
        self.h.gh_fixture("comment-add", "addComment(", &add.to_string());
    }
}

#[test]
fn delete_pending_review_refuses_a_review_this_app_did_not_create() {
    let p = pr7("carol");
    p.h.gh_fixture("pending", "states: [PENDING]",
        r#"{"data":{"node":{"reviews":{"nodes":[{"id":"PRR_9","createdAt":"2026-10-17T10:00:00Z"}]}}}}"#);
    p.h.gh_fixture("post-delete", "deletePullRequestReview(",
        r#"{"data":{"deletePullRequestReview":{"pullRequestReview":{"id":"PRR_9"}}}}"#);
    let d = p.edit(&p.app.post_draft("PR_7").unwrap(), "COMMENT", "Notes.");
    assert!(p.app.post_review(d.id).is_err());

    assert!(p.app.delete_pending_review(d.id).is_err());
    assert!(p.app.delete_pending_review(12345).is_err());
    assert!(p.h.gh_writes().is_empty(), "nothing deleted");
}

#[test]
fn post_as_comment_sends_the_previewed_markdown_as_one_pr_comment_and_badges_its_findings() {
    let p = pr7("carol");
    p.github_accepts_comment();

    let d = p.app.comment_draft("PR_7", None).unwrap();
    assert_eq!(d.account, "alice");
    assert_eq!(d.body, format!("The AI summary.\n\n{}", findings_markdown(&p)));
    assert_eq!(d.findings, [p.finding("Hook runs twice"), p.finding("Whole file"), p.finding("Name the hook")]);
    assert!(p.h.gh_writes().is_empty(), "the preview writes nothing");

    assert_eq!(p.app.post_comment(d.id).unwrap(), COMMENT_URL);

    let w = p.writes();
    assert_eq!(w.len(), 1, "one comment");
    assert!(w[0]["query"].as_str().unwrap().contains("addComment("));
    assert_eq!(w[0]["variables"], json!({ "subject": "PR_7", "body": d.body }));
    let tokens = p.h.gh_tokens();
    let calls = p.h.calls("gh");
    assert!(calls.iter().zip(&tokens).filter(|(c, _)| c.contains("mutation")).all(|(_, t)| t == "gho_alice"));
    for f in p.app.review("PR_7").unwrap().unwrap().findings {
        let included = ["Hook runs twice", "Name the hook", "Whole file"].contains(&f.title.as_str());
        let badge = f.posted.as_ref().map(|b| (b.kind.as_str(), b.id.as_str(), b.url.as_str(), b.commit.as_str()));
        assert_eq!(badge, included.then_some(("pr_comment", "IC_1", COMMENT_URL, p.head.as_str())), "{}", f.title);
    }
    assert!(p.app.post_draft("PR_7").unwrap().comments.is_empty(), "posted Findings leave the review preview");
    assert!(p.app.comment_draft("PR_7", None).unwrap().findings.is_empty(), "and later comments");
}

#[test]
fn post_as_comment_from_a_card_covers_just_that_finding_and_keeps_the_user_s_edit() {
    let p = pr7("carol");
    p.github_accepts_comment();
    let hook = p.finding("Hook runs twice");

    let d = p.app.comment_draft("PR_7", Some(hook)).unwrap();
    assert_eq!(d.body, format!("### Hook runs twice\n\n_Must fix · 90% confidence_ · [src/lib.rs:1]({}#L1)\n\nbegin() is also called by main.\n", blob(&p)));
    assert_eq!(d.findings, [hook]);
    p.app.save_comment_draft(d.id, "Runs twice, see main.").unwrap();

    drop(p.app);
    let app = p.h.app();
    let again = app.comment_draft("PR_7", Some(hook)).unwrap();
    assert_eq!((again.id, again.body.as_str()), (d.id, "Runs twice, see main."));
    let whole = app.comment_draft("PR_7", None).unwrap();
    assert_eq!(whole.findings.len(), 3, "the whole-review comment is its own preview");
    assert_ne!(whole.id, d.id);
    app.save_comment_draft(whole.id, "All of it.").unwrap();

    let d = app.comment_draft("PR_7", Some(hook)).unwrap();
    assert_eq!(d.body, "Runs twice, see main.");
    assert_eq!(app.comment_draft("PR_7", None).unwrap().body, "All of it.");
    app.post_comment(d.id).unwrap();

    let writes = p.h.gh_writes();
    assert_eq!(writes.len(), 1);
    let body: Value = serde_json::from_str(writes[0].split_once(" --input - ").unwrap().1).unwrap();
    assert_eq!(body["variables"]["body"], "Runs twice, see main.", "the edited preview's text");
    assert_eq!(app.comment_draft("PR_7", None).unwrap().body, "All of it.", "posting one leaves the other");
    let posted: Vec<String> =
        app.review("PR_7").unwrap().unwrap().findings.into_iter().filter(|f| f.posted.is_some()).map(|f| f.title).collect();
    assert_eq!(posted, ["Hook runs twice"]);
}

#[test]
fn a_comment_posts_only_from_a_stored_draft_with_a_body() {
    let p = pr7("carol");
    p.github_accepts_comment();
    assert!(p.app.post_comment(12345).is_err());
    let d = p.app.comment_draft("PR_7", None).unwrap();
    p.app.save_comment_draft(d.id, "  ").unwrap();
    assert!(p.app.post_comment(d.id).unwrap_err().contains("empty"));
    assert!(p.h.gh_writes().is_empty());
}

#[test]
fn resolved_on_github_lists_only_resolved_threads_and_their_first_comments() {
    let p = pr7("carol");
    let threads = json!({ "data": { "node": { "reviewThreads": { "nodes": [
        { "id": "T_1", "isResolved": true, "comments": { "nodes": [{ "id": "C_1" }] } },
        { "id": "T_2", "isResolved": false, "comments": { "nodes": [{ "id": "C_2" }] } }
    ] } } } });
    // Sorts before "pr-context", whose match also fits this query.
    p.h.gh_fixture("a-resolved", "isResolved", &threads.to_string());

    assert_eq!(p.app.resolved_on_github("PR_7").unwrap(), vec!["T_1", "C_1"]);
}

const APPROVE_URL: &str = "https://github.com/acme/web/pull/7#pullrequestreview-2";

#[test]
fn approve_submits_one_approve_review_on_the_polled_head_as_the_project_account() {
    let p = pr7("carol");
    assert_eq!(p.app.approve_account("PR_7").unwrap().as_deref(), Some("alice"));
    let ok = json!({ "data": { "addPullRequestReview": { "pullRequestReview": { "id": "PRR_2", "url": APPROVE_URL } } } });
    p.h.gh_fixture("approve", "addPullRequestReview(", &ok.to_string());

    assert_eq!(p.app.approve("PR_7", Some("Ship it.")).unwrap(), APPROVE_URL);

    let w = p.writes();
    assert_eq!(w.len(), 1, "one write");
    assert_eq!(w[0]["variables"], json!({ "pr": "PR_7", "sha": p.head, "event": "APPROVE", "body": "Ship it." }));
    let tokens = p.h.gh_tokens();
    let calls = p.h.calls("gh");
    assert!(calls.iter().zip(&tokens).filter(|(c, _)| c.contains("mutation")).all(|(_, t)| t == "gho_alice"));
}

#[test]
fn approve_without_a_body_sends_none() {
    let p = pr7("carol");
    let ok = json!({ "data": { "addPullRequestReview": { "pullRequestReview": { "id": "PRR_2", "url": APPROVE_URL } } } });
    p.h.gh_fixture("approve", "addPullRequestReview(", &ok.to_string());
    p.app.approve("PR_7", Some("  ")).unwrap();
    assert_eq!(p.writes()[0]["variables"]["body"], Value::Null);
}

#[test]
fn my_own_pr_cannot_be_approved_and_nothing_is_written() {
    let p = pr7("alice");
    assert_eq!(p.app.approve_account("PR_7").unwrap(), None);
    assert!(p.app.approve("PR_7", None).unwrap_err().contains("own"));
    assert!(p.h.gh_writes().is_empty());
}

#[test]
fn a_pr_i_already_approved_cannot_be_approved_again() {
    let p = pr7("carol");
    let mut node = pr_node(7, "main", "feature");
    node["headRefOid"] = json!(p.head);
    node["viewerLatestReview"] = json!({ "state": "APPROVED", "submittedAt": "2026-12-01T10:00:00Z", "commit": { "oid": p.head } });
    let page = json!({ "data": { "search": {
        "issueCount": 1, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [node]
    } } });
    p.h.gh_fixture("search", "api graphql", &page.to_string());
    p.app.poll_inbox().unwrap();

    assert_eq!(p.app.approve_account("PR_7").unwrap(), None);
    assert!(p.app.approve("PR_7", None).unwrap_err().contains("already"));
    assert!(p.h.gh_writes().is_empty());
}
