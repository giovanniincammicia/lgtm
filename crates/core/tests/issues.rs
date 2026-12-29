mod support;

use lgtm_core::{App, IssuesView};
use serde_json::{Value, json};
use support::Harness;

fn issue(n: u64, repo: &str, labels: &[&str]) -> Value {
    json!({
        "number": n, "title": format!("Issue {n}"), "url": format!("https://github.com/{repo}/issues/{n}"),
        "updatedAt": format!("2026-10-18T08:{:02}:00Z", n % 60),
        "repository": { "nameWithOwner": repo },
        "labels": { "nodes": labels.iter().map(|l| json!({ "name": l, "color": "ededed" })).collect::<Vec<_>>() }
    })
}

fn page(nodes: &[Value]) -> String {
    json!({ "data": { "search": { "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes } } }).to_string()
}

fn project(h: &Harness, repos: &[&str]) -> (App, i64) {
    h.gh_accounts(&[("alice", true)]);
    for r in repos {
        h.gh_fixture(&format!("reach-{}", r.replace('/', "-")), &format!("api repos/{r} "), &format!("{r}\n"));
    }
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    for r in repos {
        app.add_repo(work, r).unwrap();
    }
    (app, work)
}

fn lanes(v: &IssuesView) -> Vec<(String, Vec<u64>)> {
    v.lanes.iter().map(|l| (l.title.clone(), l.issues.iter().map(|i| i.number).collect())).collect()
}

fn lane(title: &str, issues: &[u64]) -> (String, Vec<u64>) {
    (title.into(), issues.to_vec())
}

#[test]
fn open_issues_sit_in_the_leftmost_default_lane_they_match_and_triage_takes_the_rest() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    let web = "acme/web";
    h.gh_fixture(
        "search",
        "GH_TOKEN=gho_alice api graphql",
        &page(&[
            issue(1, web, &[]),
            issue(2, web, &["question"]),
            issue(3, web, &["bug"]),
            issue(4, web, &["Enhancement"]),
            issue(5, web, &["enhancement", "bug"]),
            issue(6, web, &["wontfix"]),
        ]),
    );

    let view = app.issues(work).unwrap();

    assert_eq!(lanes(&view), [lane("Triage", &[1, 2, 6]), lane("bug", &[3, 5]), lane("enhancement", &[4])]);
    assert_eq!(view.lanes[0].label, None, "Triage has no label");
    assert_eq!(view.lanes[1].label.as_deref(), Some("bug"));
    let search = h.calls("gh").into_iter().find(|c| c.contains("is:issue")).unwrap();
    assert!(search.contains("is:open") && search.contains("repo:acme/web"), "{search}");
    assert!(h.calls("gh").iter().all(|c| !c.contains("triage-labels")), "no label file lookup");
    assert!(h.gh_writes().is_empty());
}

#[test]
fn empty_lanes_still_show_in_order() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[]));

    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[]), lane("bug", &[]), lane("enhancement", &[])]);
}

#[test]
fn the_global_lane_list_is_editable_and_its_order_decides_ties() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    let web = "acme/web";
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[issue(1, web, &["bug", "p1"]), issue(2, web, &["bug"])]));
    assert_eq!(app.lanes(None).unwrap(), Some(vec!["bug".to_string(), "enhancement".into()]), "defaults");

    app.set_lanes(None, Some(vec![" p1 ".into(), "bug".into()])).unwrap();

    assert_eq!(app.lanes(None).unwrap(), Some(vec!["p1".to_string(), "bug".into()]), "trimmed");
    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[]), lane("p1", &[1]), lane("bug", &[2])]);

    app.set_lanes(None, Some(vec![])).unwrap();
    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[1, 2])], "Triage alone takes everything");

    app.set_lanes(None, None).unwrap();
    assert_eq!(app.lanes(None).unwrap(), Some(vec!["bug".to_string(), "enhancement".into()]), "reset to defaults");
}

#[test]
fn a_project_may_override_the_global_lanes_and_drop_its_override() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[issue(1, "acme/web", &["question", "bug"])]));
    assert_eq!(app.lanes(Some(work)).unwrap(), None, "no override yet");

    app.set_lanes(Some(work), Some(vec!["question".into()])).unwrap();

    assert_eq!(app.lanes(Some(work)).unwrap(), Some(vec!["question".to_string()]));
    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[]), lane("question", &[1])]);
    assert_eq!(app.lanes(None).unwrap(), Some(vec!["bug".to_string(), "enhancement".into()]), "global untouched");

    app.set_lanes(Some(work), None).unwrap();
    assert_eq!(app.lanes(Some(work)).unwrap(), None);
    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[]), lane("bug", &[1]), lane("enhancement", &[])]);
    assert!(app.set_lanes(Some(999), Some(vec![])).is_err(), "no such Project");
}

#[test]
fn a_lane_list_with_blank_or_repeated_labels_is_refused() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);

    assert!(app.set_lanes(None, Some(vec!["bug".into(), " ".into()])).is_err());
    assert!(app.set_lanes(Some(work), Some(vec!["bug".into(), "BUG".into()])).is_err());
    assert_eq!(app.lanes(None).unwrap(), Some(vec!["bug".to_string(), "enhancement".into()]));
    assert_eq!(app.lanes(Some(work)).unwrap(), None);
}

#[test]
fn the_issues_view_peek_asks_as_the_projects_account() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    let issue = json!({ "data": { "repository": { "issue": {
        "number": 3, "title": "Token expiry", "state": "OPEN", "url": "https://github.com/acme/web/issues/3",
        "labels": { "nodes": [] }, "assignees": { "nodes": [] }, "body": "one"
    } } } });
    h.gh_fixture("peek", "GH_TOKEN=gho_alice api graphql", &issue.to_string());

    let peek = app.project_issue_peek(work, "acme/web", 3).unwrap();

    assert_eq!((peek.title.as_str(), peek.body.as_str()), ("Token expiry", "one"));
    assert!(h.calls("gh").last().unwrap().contains("n=3"));
}

#[test]
fn a_repos_own_labels_are_cached_with_the_inbox_poll_and_offered_per_project() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web", "acme/api"]);
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[]));
    h.gh_fixture("labels-web", "repos/acme/web/labels", "bug\nready-for-agent\nneeds-triage\n");
    h.gh_fixture("labels-api", "repos/acme/api/labels", "bug\nWontfix\n");
    assert_eq!(app.repo_labels(Some(work)).unwrap(), Vec::<String>::new(), "nothing before the first poll");
    assert_eq!(app.issues(work).unwrap().repos[0].labels, None, "unknown, not empty");

    app.poll_inbox().unwrap();

    assert_eq!(app.repo_labels(Some(work)).unwrap(), ["bug", "needs-triage", "ready-for-agent", "Wontfix"]);
    let view = app.issues(work).unwrap();
    let web = view.repos.iter().find(|r| r.name == "acme/web").unwrap();
    assert_eq!(web.labels.as_deref(), Some(&["bug".to_string(), "ready-for-agent".into(), "needs-triage".into()][..]));
    assert!(h.gh_writes().is_empty());
}

#[test]
fn a_repos_labels_are_fetched_again_only_after_a_day() {
    let h = Harness::new();
    let (app, _) = project(&h, &["acme/web", "acme/api"]);
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[]));
    h.gh_fixture("labels-web", "repos/acme/web/labels", "bug\n");
    h.gh_fixture("labels-api", "repos/acme/api/labels", "bug\n");
    let label_calls = || h.calls("gh").iter().filter(|c| c.contains("/labels")).count();

    app.poll_inbox().unwrap();
    assert_eq!(label_calls(), 2);
    *h.now.lock().unwrap() += chrono::Duration::hours(23);
    app.poll_inbox().unwrap();
    assert_eq!(label_calls(), 2, "a poll within a day reuses the stored labels");
    *h.now.lock().unwrap() += chrono::Duration::hours(2);
    app.poll_inbox().unwrap();
    assert_eq!(label_calls(), 4);
}

#[test]
fn without_chosen_lanes_the_triage_labels_a_repo_has_become_the_lanes() {
    let h = Harness::new();
    let (app, work) = project(&h, &["acme/web"]);
    h.gh_fixture("search", "GH_TOKEN=gho_alice api graphql", &page(&[issue(1, "acme/web", &["ready-for-agent"])]));
    h.gh_fixture("labels-web", "repos/acme/web/labels", "bug\nready-for-human\nReady-For-Agent\nneeds-triage\nwontfix\n");

    assert_eq!(lanes(&app.issues(work).unwrap()).len(), 3, "bug and enhancement until the labels are known");
    app.poll_inbox().unwrap();

    let view = app.issues(work).unwrap();
    assert_eq!(
        lanes(&view),
        [lane("Triage", &[]), lane("needs-triage", &[]), lane("Ready-For-Agent", &[1]), lane("ready-for-human", &[]), lane("wontfix", &[])]
    );
    assert_eq!(app.lanes(None).unwrap().unwrap()[0], "needs-triage", "the Settings list shows them too");

    app.set_lanes(None, Some(vec!["bug".into()])).unwrap();
    assert_eq!(lanes(&app.issues(work).unwrap()), [lane("Triage", &[1]), lane("bug", &[])], "a chosen list wins");
}
