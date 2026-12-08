//! Repo setup: new repos start with auto-review off, and each newly found repo (a PR's repo
//! first tracked through the Inbox, or a clone of an untracked repo under the Repos folders)
//! is asked about once, until set up or skipped.

mod support;

use std::{fs, path::Path, process::Command};

use lgtm_core::{App, PendingRepo};
use serde_json::{Value, json};
use support::{Harness, remote::pr_node};

const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","description":"Opus 5.5 · Best for everyday, complex tasks"}]}}}
"#;

/// alice reaches acme/web, acme/api and acme/new; bob reaches nothing. `~/Projects` is the
/// Repos folder.
fn setup() -> Harness {
    let h = Harness::new();
    h.app().set_repos_folders(&[h.home().join("Projects")]).unwrap();
    h.install_fake("git");
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    for repo in ["acme/web", "acme/api", "acme/new"] {
        h.gh_fixture(&format!("reach-{}", repo.replace('/', "-")), &format!("GH_TOKEN=gho_alice api repos/{repo} "), &format!("{repo}\n"));
        h.gh_fixture_err(&format!("noreach-{}", repo.replace('/', "-")), &format!("GH_TOKEN=gho_bob api repos/{repo} "), "gh: Not Found (HTTP 404)\n");
    }
    h
}

/// Fake `gh`'s Inbox search returns one PR on each of `repos`.
fn search(h: &Harness, repos: &[&str]) {
    let nodes: Vec<Value> = repos
        .iter()
        .enumerate()
        .map(|(i, repo)| {
            let mut node = pr_node(i as u64 + 1, "main", "b");
            node["repository"] = json!({ "nameWithOwner": repo });
            node
        })
        .collect();
    let page = json!({ "data": { "search": {
        "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
}

fn clone_at(dir: &Path, url: &str) -> std::path::PathBuf {
    fs::create_dir_all(dir).unwrap();
    for args in [&["init", "-q"][..], &["remote", "add", "origin", url]] {
        assert!(Command::new("git").args(args).current_dir(dir).output().unwrap().status.success());
    }
    dir.to_path_buf()
}

fn pending(app: &App) -> Vec<PendingRepo> {
    app.pending_setups().unwrap()
}

fn repo(app: &App, name: &str) -> lgtm_core::Repo {
    app.repos().unwrap().into_iter().find(|r| r.name == name).unwrap()
}

#[test]
fn new_repos_start_with_auto_review_off_and_repos_from_before_keep_theirs_and_are_not_asked_about() {
    let h = setup();
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    assert!(!repo(&app, "acme/web").auto_review);
    drop(app);

    // A database from before Repo setup, holding a repo with the old default (on).
    let db = rusqlite::Connection::open(h.data_dir().join("lgtm.db")).unwrap();
    db.execute_batch(
        "DROP TABLE repos_set_up;
         INSERT INTO repos (name, first_seen) VALUES ('acme/old', '2026-10-01T00:00:00Z');
         PRAGMA user_version = 20;",
    )
    .unwrap();
    drop(db);

    let app = h.app();
    assert!(repo(&app, "acme/old").auto_review, "no migration flips it");
    assert!(pending(&app).is_empty());
}

#[test]
fn a_repo_first_tracked_through_the_inbox_and_an_untracked_clone_are_pending_and_added_repos_are_not() {
    let h = setup();
    let web = clone_at(&h.home().join("Projects/web"), "https://github.com/acme/web.git");
    let new = clone_at(&h.home().join("Projects/new"), "https://github.com/acme/new.git");
    search(&h, &["acme/web"]);
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/api").unwrap();
    app.poll_inbox().unwrap();

    assert_eq!(
        pending(&app),
        [
            PendingRepo { repo: "acme/new".into(), clone: Some(new), tracked: false },
            PendingRepo { repo: "acme/web".into(), clone: Some(web), tracked: true },
        ]
    );
    assert!(!repo(&app, "acme/web").auto_review, "its PRs show as usual, with auto-review off");
}

#[test]
fn set_up_puts_the_repo_in_a_project_links_its_clone_sets_auto_review_and_never_asks_again() {
    let h = setup();
    let web = clone_at(&h.home().join("Projects/web"), "https://github.com/acme/web.git");
    search(&h, &["acme/web"]);
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    let home = app.create_project("Home", "bob").unwrap();
    app.poll_inbox().unwrap();

    assert!(app.set_up_repo("acme/web", Some(home), None, true).is_err(), "bob can't reach it");
    assert_eq!(pending(&app).len(), 1, "a refused setup still asks");

    app.set_up_repo("acme/web", Some(work), Some(&web), true).unwrap();

    let r = repo(&app, "acme/web");
    assert_eq!((r.project, r.clone, r.auto_review), (Some(work), Some(web), true));
    assert!(pending(&app).is_empty());
    app.poll_inbox().unwrap();
    assert!(pending(&h.app()).is_empty());
}

#[test]
fn set_up_adds_an_untracked_clone_with_no_project() {
    let h = setup();
    let new = clone_at(&h.home().join("Projects/new"), "https://github.com/acme/new.git");
    let app = h.app();

    app.set_up_repo("acme/new", None, Some(&new), false).unwrap();

    let r = repo(&app, "acme/new");
    assert_eq!((r.project, r.clone, r.auto_review), (None, Some(new), false));
    assert!(pending(&app).is_empty());
}

#[test]
fn skip_keeps_the_defaults_and_an_untracked_clone_becomes_untracked() {
    let h = setup();
    clone_at(&h.home().join("Projects/web"), "https://github.com/acme/web.git");
    clone_at(&h.home().join("Projects/new"), "https://github.com/acme/new.git");
    search(&h, &["acme/web"]);
    let app = h.app();
    app.poll_inbox().unwrap();

    app.skip_repo_setup("acme/web").unwrap();
    app.skip_repo_setup("acme/new").unwrap();

    assert!(pending(&app).is_empty());
    let r = repo(&app, "acme/web");
    assert_eq!((r.project, r.clone, r.auto_review), (None, None, false));
    assert!(app.repos().unwrap().iter().all(|r| r.name != "acme/new"));
    assert!(app.clone_proposals().unwrap().iter().all(|p| p.repo != "acme/new"), "untracked");

    // A skipped repo whose PRs leave the Inbox and come back is not asked about again.
    search(&h, &[]);
    app.poll_inbox().unwrap();
    search(&h, &["acme/web"]);
    app.poll_inbox().unwrap();
    assert!(pending(&app).is_empty());
}

#[test]
fn the_accounts_that_can_reach_a_repo_are_listed_for_a_new_project() {
    let h = setup();
    assert_eq!(h.app().repo_accounts("acme/web").unwrap(), ["alice"]);
}

#[test]
fn the_cost_sentence_depends_on_the_login_and_names_the_review_model() {
    let h = setup();
    h.claude_transcript(INIT);
    let app = h.app();
    app.set_subscription_guard(40).unwrap();

    h.claude_logged_in();
    let sub = app.auto_review_cost().unwrap();
    assert_eq!(sub.text, "Each new PR is reviewed with Opus 5.5 and uses part of your 5-hour window. Auto-review pauses above 40% of it.");
    assert!(sub.guard_link);

    for (method, provider) in [("api_key", "firstParty"), ("none", "bedrock"), ("none", "vertex")] {
        h.claude_logged_in_with(method, provider);
        let api = app.auto_review_cost().unwrap();
        assert_eq!(api.text, "Each new PR is reviewed with Opus 5.5 and costs a review's worth of API usage.");
        assert!(!api.guard_link);
    }
}
