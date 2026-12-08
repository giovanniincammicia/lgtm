//! Create issue from a Finding: a stored draft the preview shows and edits, and the one call
//! a click on Create makes. Fake `gh` records every write; nothing here reaches GitHub.

mod support;

use lgtm_core::App;
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, git, pr_node},
};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus"}]}}}
"#;

const ISSUE_URL: &str = "https://github.com/acme/web/issues/42";

struct Pr7 {
    h: Harness,
    app: App,
    /// The reviewed commit.
    head: String,
}

fn lib(first: &str) -> String {
    let middle: String = (1..=20).map(|i| format!("fn f{i}() {{}}\n")).collect();
    format!("{first}\n{middle}")
}

fn call(tool: &str, args: Value) -> Value {
    json!({ "call": tool, "args": args })
}

/// PR #7 by carol in alice's Work Project, reviewed at its head with one Finding on lines 1–2.
fn pr7() -> Pr7 {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("src/lib.rs", Some(&lib("fn start() {}")))]);
    r.branch_from("feature", "main");
    r.commit(&[("src/lib.rs", Some(&lib("fn start() { begin(); }")))]);
    r.push_pr(7, "feature");
    let head = git(&r.work, &["rev-parse", "feature"]);
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    h.claude_transcript(INIT);
    let mut node = pr_node(7, "main", "feature");
    node["headRefOid"] = json!(head);
    let page = json!({ "data": { "search": {
        "issueCount": 1, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [node]
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.poll_inbox().unwrap();
    let p = Pr7 { h, app, head };
    p.run(vec![finding()]);
    p
}

fn finding() -> Value {
    call("add_finding", json!({"kind": "problem", "severity": "should_fix", "anchor": {"file": "src/lib.rs",
        "side": "new", "start_line": 1, "end_line": 2}, "category": "correctness", "confidence": 0.9,
        "title": "Config is read twice", "why": "load() also reads it at startup.", "evidence": "e"}))
}

impl Pr7 {
    /// Runs a Review whose script adds `extra` between the Section and finalize.
    fn run(&self, extra: Vec<Value>) {
        let changes: Vec<String> = self.app.pr_diff("PR_7").unwrap().changes.into_iter().map(|c| c.id).collect();
        let mut steps = vec![call("add_section", json!({"title": "Hooks", "kind": "logic", "explanation": "x",
            "impact": "amber", "impact_reason": "y"}))];
        for id in &changes {
            steps.push(call("explain_change", json!({"change_id": id, "section_id": "s1", "note": "n"})));
        }
        steps.push(call("set_impact", json!({"impact": "amber", "reason": "y", "summary": "s"})));
        steps.extend(extra);
        steps.push(call("submit_merge_confidence", json!({"score": 2, "reasons": ["r"]})));
        steps.push(call("finalize", json!({})));
        self.h.claude_script(&Value::Array(steps));
        self.app.run_review("PR_7", Some("opus"), None).unwrap();
    }

    fn finding(&self) -> lgtm_core::Finding {
        self.app.review("PR_7").unwrap().unwrap().findings.into_iter().next().unwrap()
    }
}

#[test]
fn the_preview_prefills_the_title_and_a_body_with_why_permalink_and_pr_link_and_writes_nothing() {
    let p = pr7();

    let d = p.app.issue_draft(p.finding().id).unwrap();

    assert_eq!(d.account, "alice", "the Project's account creates it");
    assert_eq!(d.repo, "acme/web", "in the PR's repo");
    assert_eq!(d.title, "Config is read twice");
    let permalink = format!("https://github.com/acme/web/blob/{}/src/lib.rs#L1-L2", p.head);
    assert_eq!(
        d.body,
        format!("load() also reads it at startup.\n\n{permalink}\n\nFlagged while reviewing https://github.com/acme/web/pull/7")
    );
    assert!(p.h.gh_writes().is_empty(), "opening the preview writes nothing");
}

impl Pr7 {
    /// GitHub knows acme/web and creates Issue #42.
    fn github_accepts(&self) {
        self.h.gh_fixture("issue-repo", "repository(owner:", r#"{"data":{"repository":{"id":"R_web"}}}"#);
        let created = json!({ "data": { "createIssue": { "issue": { "id": "I_42", "number": 42, "url": ISSUE_URL } } } });
        self.h.gh_fixture("issue-create", "createIssue(", &created.to_string());
    }

    /// Each write's GraphQL request body (fake gh logs it after the args).
    fn writes(&self) -> Vec<Value> {
        self.h
            .gh_writes()
            .iter()
            .map(|w| serde_json::from_str(w.split_once(" --input - ").expect("writes go through --input").1).unwrap())
            .collect()
    }
}

#[test]
fn create_sends_the_previewed_draft_as_the_projects_account_and_badges_the_finding() {
    let p = pr7();
    p.github_accepts();
    let f = p.finding().id;
    let d = p.app.issue_draft(f).unwrap();
    p.app.save_issue_draft(d.id, "Read the config once", "Edited body.").unwrap();
    let d = p.app.issue_draft(f).unwrap();
    assert_eq!((d.title.as_str(), d.body.as_str()), ("Read the config once", "Edited body."), "edits are kept");
    assert!(p.h.gh_writes().is_empty());

    let badge = p.app.create_issue(d.id).unwrap().issue;

    let w = p.writes();
    assert_eq!(w.len(), 1, "one Issue created");
    assert_eq!(w[0]["variables"], json!({ "repo": "R_web", "title": "Read the config once", "body": "Edited body." }));
    assert_eq!(p.h.gh_tokens().last().unwrap(), "gho_alice");
    assert_eq!((badge.number, badge.url.as_str()), (42, ISSUE_URL));
    assert_eq!(p.finding().issue, Some(badge), "the Finding shows Issue #42");
    let again = p.app.create_issue(d.id).unwrap_err();
    assert!(again.contains("open the preview again"), "the draft is gone: {again}");
    let d = p.app.issue_draft(f).unwrap();
    let twice = p.app.create_issue(d.id).unwrap_err();
    assert!(twice.contains("already has Issue #42"), "{twice}");
    assert_eq!(p.writes().len(), 1);
}

#[test]
fn an_empty_title_is_refused_and_a_github_error_keeps_the_draft() {
    let p = pr7();
    let d = p.app.issue_draft(p.finding().id).unwrap();
    p.app.save_issue_draft(d.id, "  ", "b").unwrap();
    let err = p.app.create_issue(d.id).unwrap_err();
    assert!(err.contains("Write a title"), "{err}");
    assert!(p.h.gh_writes().is_empty(), "nothing sent");

    p.app.save_issue_draft(d.id, "t", "b").unwrap();
    p.h.gh_fixture("issue-repo", "repository(owner:", r#"{"data":{"repository":{"id":"R_web"}}}"#);
    p.h.gh_fixture_err("issue-create", "createIssue(", "Issues are disabled for this repository");
    let err = p.app.create_issue(d.id).unwrap_err();
    assert!(err.contains("Issues are disabled"), "GitHub's error as it gave it: {err}");
    assert_eq!(p.finding().issue, None);
    assert_eq!(p.app.issue_draft(p.finding().id).unwrap().title, "t", "the draft stays");
}

#[test]
fn a_rerun_carries_the_issue_badge_to_the_findings_copy() {
    let p = pr7();
    p.github_accepts();
    let f = p.finding().id;
    let d = p.app.issue_draft(f).unwrap();
    let badge = p.app.create_issue(d.id).unwrap().issue;

    p.run(vec![call("mark_prior_finding", json!({"finding_id": format!("f{f}"), "result": "still_open"}))]);

    let copy = p.finding();
    assert_ne!(copy.id, f, "a new Run's copy");
    assert_eq!(copy.issue, Some(badge));
}

impl Pr7 {
    /// alice's clone of acme/web, linked; the system opener is faked.
    fn link_clone(&self) {
        self.h.install_opener();
        let clone = self.h.path("My Projects/web");
        std::fs::create_dir_all(&clone).unwrap();
        git(&clone, &["init", "-q"]);
        git(&clone, &["remote", "add", "origin", "https://github.com/acme/web.git"]);
        self.app.link_clone("acme/web", &clone).unwrap();
    }

    /// Waits for the detached opener to record its call.
    fn opener_calls(&self) -> Vec<String> {
        for _ in 0..100 {
            if !self.h.calls("opener").is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.h.calls("opener")
    }

    /// Issue #42 on GitHub now carries `labels`.
    fn issue_labels(&self, labels: &[&str]) {
        let labels: Vec<Value> = labels.iter().map(|l| json!({ "name": l, "color": "ededed" })).collect();
        let issue = json!({ "number": 42, "title": "t", "state": "OPEN", "url": ISSUE_URL,
            "repository": { "nameWithOwner": "acme/web" }, "labels": { "nodes": labels } });
        self.h.gh_fixture("issue-labels", "issue(number: 42)", &json!({ "data": { "i0": { "issue": issue } } }).to_string());
    }
}

#[test]
fn by_default_creating_an_issue_opens_nothing() {
    let p = pr7();
    p.github_accepts();
    p.link_clone();
    assert_eq!(p.app.after_create_issue().unwrap(), "nothing");
    let d = p.app.issue_draft(p.finding().id).unwrap();

    let created = p.app.create_issue(d.id).unwrap();

    assert_eq!(created.issue.number, 42);
    assert!(created.triage.is_none());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(p.h.calls("opener").is_empty());
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS opens through /usr/bin/open by full path: no fake can stand in")]
fn when_the_setting_says_so_create_opens_triage_on_the_new_issue_passing_only_its_number() {
    let p = pr7();
    p.github_accepts();
    p.link_clone();
    assert!(p.app.set_after_create_issue("ask").is_err());
    p.app.set_after_create_issue("triage").unwrap();
    p.app.save_prompt("triage_issue", "Triage #{{issue}}").unwrap();
    let d = p.app.issue_draft(p.finding().id).unwrap();

    let created = p.app.create_issue(d.id).unwrap();

    assert_eq!(created.issue.number, 42);
    let launch = created.triage.expect("triage tried").expect("triage opened");
    assert_eq!(launch.via, "desktop");
    let calls = p.opener_calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with("claude://code/new?q=Triage%20%2342&folder="), "{}", calls[0]);
    assert!(launch.command.contains("claude 'Triage #42'"), "{}", launch.command);
}

#[test]
fn without_a_linked_clone_the_issue_is_still_created_and_triage_says_why_it_did_not_open() {
    let p = pr7();
    p.github_accepts();
    p.app.set_after_create_issue("triage").unwrap();
    let d = p.app.issue_draft(p.finding().id).unwrap();

    let created = p.app.create_issue(d.id).unwrap();

    assert_eq!(p.finding().issue, Some(created.issue));
    let err = created.triage.unwrap().unwrap_err();
    assert!(err.contains("Link a clone"), "{err}");
}

#[test]
fn the_badge_names_the_lane_the_issue_sits_in_now() {
    let p = pr7();
    p.github_accepts();
    let f = p.finding().id;
    assert!(p.app.issue_lane(f).is_err(), "no Issue yet");
    let d = p.app.issue_draft(f).unwrap();
    p.app.create_issue(d.id).unwrap();

    p.issue_labels(&["question"]);
    assert_eq!(p.app.issue_lane(f).unwrap(), "Triage", "not triaged yet");

    p.issue_labels(&["enhancement", "bug"]);
    assert_eq!(p.app.issue_lane(f).unwrap(), "bug", "the leftmost Lane it matches");
    assert_eq!(p.h.gh_tokens().last().unwrap(), "gho_alice", "asked as the Project's account");
}
