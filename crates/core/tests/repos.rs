mod support;

use lgtm_core::{PickerRepo, Repo};
use serde_json::json;
use support::{Harness, remote::pr_node};

/// alice can reach acme/web and acme/api; bob can reach bob/dots.
fn setup() -> Harness {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    h.gh_fixture("list-alice", "GH_TOKEN=gho_alice api --paginate user/repos", "acme/web\nacme/api\n");
    h.gh_fixture("list-bob", "GH_TOKEN=gho_bob api --paginate user/repos", "bob/dots\n");
    for (login, repo) in [("alice", "acme/web"), ("alice", "acme/api"), ("bob", "bob/dots")] {
        h.gh_fixture(
            &format!("reach-{login}-{}", repo.replace('/', "-")),
            &format!("GH_TOKEN=gho_{login} api repos/{repo} "),
            &format!("{repo}\n"),
        );
    }
    h
}

fn picker(name: &str, project: Option<i64>) -> PickerRepo {
    PickerRepo { name: name.into(), project }
}

fn names(repos: &[Repo]) -> Vec<(&str, Option<i64>)> {
    repos.iter().map(|r| (r.name.as_str(), r.project)).collect()
}

#[test]
fn the_picker_lists_every_repo_the_projects_account_can_reach() {
    let h = setup();
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    let home = app.create_project("Home", "bob").unwrap();

    assert_eq!(app.repo_picker(work).unwrap(), [picker("acme/web", None), picker("acme/api", None)]);
    assert_eq!(app.repo_picker(home).unwrap(), [picker("bob/dots", None)]);
    assert!(h.gh_writes().is_empty());
}

#[test]
fn a_typed_owner_repo_is_added_with_first_seen_time_and_auto_review_off() {
    let h = setup();
    h.gh_fixture("reach-alice-ACME-Web", "GH_TOKEN=gho_alice api repos/ACME/Web ", "acme/web\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();

    // GitHub's spelling wins over what was typed.
    app.add_repo(work, " ACME/Web ").unwrap();
    *h.now.lock().unwrap() += chrono::Duration::hours(1);
    app.add_repo(work, "acme/api").unwrap();

    let repos = h.app().repos().unwrap();
    assert_eq!(names(&repos), [("acme/api", Some(work)), ("acme/web", Some(work))]);
    assert!(repos.iter().all(|r| !r.auto_review));
    assert_eq!(repos[0].first_seen, "2026-10-18T10:00:00Z");
    assert_eq!(repos[1].first_seen, "2026-10-18T09:00:00Z");
    assert_eq!(app.repo_picker(work).unwrap(), [picker("acme/web", Some(work)), picker("acme/api", Some(work))]);
    assert!(app.add_repo(work, "acme").is_err(), "needs owner/repo");
    assert!(app.add_repo(work, "acme/../user").is_err());
    assert!(h.gh_writes().is_empty());
}

#[test]
fn a_repo_belongs_to_at_most_one_project_and_only_one_whose_account_reaches_it() {
    let h = setup();
    h.gh_fixture_err("reach-bob-acme-web", "GH_TOKEN=gho_bob api repos/acme/web ", "gh: Not Found (HTTP 404)\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    let oss = app.create_project("OSS", "alice").unwrap();
    let home = app.create_project("Home", "bob").unwrap();
    app.add_repo(work, "acme/web").unwrap();

    // Greyed out in another Project's picker, and adding it there is refused.
    assert_eq!(app.repo_picker(oss).unwrap()[0], picker("acme/web", Some(work)));
    assert!(app.add_repo(oss, "acme/web").unwrap_err().contains("Work"));

    let blocked = app.move_repo("acme/web", Some(home)).unwrap_err();
    assert!(blocked.contains("bob") && blocked.contains("acme/web"), "{blocked}");
    assert!(app.add_repo(home, "acme/nope").is_err());
    assert_eq!(names(&app.repos().unwrap()), [("acme/web", Some(work))]);

    app.move_repo("acme/web", Some(oss)).unwrap();
    assert_eq!(names(&app.repos().unwrap()), [("acme/web", Some(oss))]);
    assert!(h.gh_writes().is_empty());
}

#[test]
fn removing_a_repo_or_deleting_its_project_moves_it_and_its_reviews_to_no_project() {
    let h = setup();
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.add_repo(work, "acme/api").unwrap();

    // A Review (queued) of a PR in each repo.
    let mut api = pr_node(8, "main", "feature");
    api["id"] = json!("PR_8");
    api["url"] = json!("https://github.com/acme/api/pull/8");
    api["repository"] = json!({ "nameWithOwner": "acme/api" });
    let page = json!({ "data": { "search": {
        "issueCount": 2, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [pr_node(7, "main", "feature"), api]
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    app.poll_inbox().unwrap();
    for pr in ["PR_7", "PR_8"] {
        app.queue_review(pr, None, None).unwrap();
    }

    app.move_repo("acme/web", None).unwrap();
    assert_eq!(names(&app.repos().unwrap()), [("acme/api", Some(work)), ("acme/web", None)]);
    app.delete_project(work).unwrap();
    assert_eq!(names(&app.repos().unwrap()), [("acme/api", None), ("acme/web", None)]);

    for pr in ["PR_7", "PR_8"] {
        assert!(app.review_state(pr).unwrap().is_some(), "{pr}'s Review stays");
    }
}
