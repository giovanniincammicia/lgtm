mod support;

use lgtm_core::{Inbox, InboxProject, Size, Status};
use serde_json::{Value, json};
use support::Harness;

/// A search-result PR node: open, not mine, nothing requested or reviewed, unless `extra` says so.
fn pr(n: u64, repo: &str, extra: Value) -> Value {
    let mut node = json!({
        "id": format!("PR_{repo}_{n}"), "number": n, "title": format!("PR {n}"),
        "url": format!("https://github.com/{repo}/pull/{n}"),
        "isDraft": false, "updatedAt": format!("2026-10-18T08:{:02}:00Z", n % 60), "viewerDidAuthor": false,
        "repository": { "nameWithOwner": repo }, "author": { "login": "carol" },
        "headRefOid": "abc", "baseRefName": "main", "headRefName": format!("b{n}"), "isCrossRepository": false,
        "additions": 10, "deletions": 2, "changedFiles": 1, "mergeable": "MERGEABLE", "reviewDecision": null,
        "statusCheckRollup": { "state": "SUCCESS" },
        "reviewRequests": { "nodes": [] }, "viewerLatestReview": null,
        "closingIssuesReferences": { "nodes": [] }, "stack": null, "stackEntry": null,
        "baseRef": { "associatedPullRequests": { "nodes": [] } }
    });
    for (k, v) in extra.as_object().unwrap() {
        node[k] = v.clone();
    }
    node
}

fn page(nodes: &[Value]) -> String {
    json!({ "data": { "rateLimit": null, "search": {
        "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
    } } })
    .to_string()
}

/// `gh api graphql` as `login` answers with these PRs.
fn search(h: &Harness, login: &str, nodes: &[Value]) {
    h.gh_fixture(&format!("search-{login}"), &format!("GH_TOKEN=gho_{login} api graphql"), &page(nodes));
}

fn requested(login: &str) -> Value {
    json!({ "nodes": [{ "requestedReviewer": { "__typename": "User", "login": login } }] })
}

/// (status, PR numbers) per shown group.
fn groups(p: &InboxProject) -> Vec<(Status, Vec<u64>)> {
    p.groups.iter().map(|g| (g.status, g.prs.iter().map(|pr| pr.number).collect())).collect()
}

fn project<'a>(inbox: &'a Inbox, name: &str) -> &'a InboxProject {
    inbox.projects.iter().find(|p| p.name == name).unwrap()
}

#[test]
fn prs_are_sorted_into_status_groups_in_the_fixed_order_with_empty_groups_hidden() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    let web = "acme/web";
    search(
        &h,
        "alice",
        &[
            pr(1, web, json!({})),
            pr(2, web, json!({ "viewerDidAuthor": true, "isDraft": true })),
            pr(3, web, json!({ "viewerDidAuthor": true, "reviewDecision": "APPROVED" })),
            pr(4, web, json!({ "viewerDidAuthor": true, "reviewDecision": "CHANGES_REQUESTED" })),
            pr(5, web, json!({ "reviewRequests": requested("alice") })),
            pr(6, web, json!({ "viewerDidAuthor": true, "reviewDecision": "REVIEW_REQUIRED" })),
            pr(7, web, json!({ "viewerLatestReview": { "state": "COMMENTED", "submittedAt": "2026-10-17T00:00:00Z", "commit": { "oid": "abc" } } })),
            // Approved but failing CI or conflicting is still waiting.
            pr(8, web, json!({ "viewerDidAuthor": true, "reviewDecision": "APPROVED", "statusCheckRollup": { "state": "FAILURE" } })),
            pr(9, web, json!({ "viewerDidAuthor": true, "reviewDecision": "APPROVED", "mergeable": "CONFLICTING" })),
            // A re-request after my review puts it back in Needs my review; most recently updated first.
            pr(10, web, json!({ "reviewRequests": requested("alice"), "viewerLatestReview": { "state": "APPROVED", "submittedAt": null, "commit": null } })),
            // Requested from someone else only.
            pr(11, web, json!({ "reviewRequests": requested("dave") })),
        ],
    );

    let inbox = app.poll_inbox().unwrap();

    assert_eq!(
        groups(project(&inbox, "Work")),
        [
            (Status::NeedsMyReview, vec![10, 5]),
            (Status::MineChangesRequested, vec![4]),
            (Status::MineReadyToMerge, vec![3]),
            (Status::MineWaiting, vec![9, 8, 6]),
            (Status::MineDrafts, vec![2]),
            (Status::ReviewedByMe, vec![7]),
            (Status::OtherInvolvement, vec![11, 1]),
        ]
    );
    let first = &project(&inbox, "Work").groups[0].prs[1];
    assert_eq!((first.title.as_str(), first.repository.name_with_owner.as_str()), ("PR 5", web));
    assert_eq!(first.author.as_ref().unwrap().login, "carol");
    assert_eq!(first.account, "alice");
    assert!(h.gh_writes().is_empty());
}

#[test]
fn a_review_requested_from_my_team_needs_my_review() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();
    let team = |slug: &str| json!({ "nodes": [{ "requestedReviewer": { "__typename": "Team", "slug": slug } }] });
    // #2 asks another team: alice only reviewed it, so GitHub's review-requested search leaves it out.
    search(&h, "alice", &[pr(1, "acme/web", json!({ "reviewRequests": team("backend") })), pr(2, "acme/web", json!({ "reviewRequests": team("design") }))]);
    // Sorts before "search-alice", so it answers the review-requested search.
    h.gh_fixture("requested-alice", "review-requested:@me", &page(&[pr(1, "acme/web", json!({ "reviewRequests": team("backend") }))]));

    let inbox = app.poll_inbox().unwrap();

    assert_eq!(
        groups(project(&inbox, "No Project")),
        [(Status::NeedsMyReview, vec![1]), (Status::OtherInvolvement, vec![2])]
    );
}

#[test]
fn a_pr_seen_by_two_accounts_appears_once_through_the_first_account() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    let app = h.app();
    // bob is asked to review #1, but alice (listed first) reached it first, so it counts as hers.
    search(&h, "alice", &[pr(1, "acme/web", json!({})), pr(2, "acme/web", json!({}))]);
    search(&h, "bob", &[pr(1, "acme/web", json!({ "reviewRequests": requested("bob") })), pr(3, "bob/dots", json!({}))]);

    let inbox = app.poll_inbox().unwrap();

    let none = project(&inbox, "No Project");
    let prs: Vec<(u64, &str)> =
        none.groups.iter().flat_map(|g| &g.prs).map(|p| (p.number, p.account.as_str())).collect();
    assert_eq!(prs, [(3, "bob"), (2, "alice"), (1, "alice")]);
    assert_eq!(groups(none), [(Status::OtherInvolvement, vec![3, 2, 1])]);
    // Three searches per account (authored, review requested, reviewed), each with its own token.
    let with_token: Vec<_> = h.gh_tokens().into_iter().filter(|t| !t.is_empty()).collect();
    assert_eq!(with_token, ["gho_alice", "gho_alice", "gho_alice", "gho_bob", "gho_bob", "gho_bob"]);
    // Repos first seen in the Inbox are known from then on, under "No Project".
    let repos: Vec<_> = app.repos().unwrap().into_iter().map(|r| (r.name, r.project)).collect();
    assert_eq!(repos, [("acme/web".to_owned(), None), ("bob/dots".to_owned(), None)]);
}

#[test]
fn an_account_whose_search_fails_keeps_its_prs_while_the_others_refresh() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    let app = h.app();
    search(&h, "alice", &[pr(1, "acme/web", json!({}))]);
    search(&h, "bob", &[pr(2, "bob/dots", json!({}))]);
    assert_eq!(app.poll_inbox().unwrap().poll_error, None);

    h.gh_fixture_err("search-alice", "GH_TOKEN=gho_alice api graphql", "HTTP 502: Bad Gateway");
    search(&h, "bob", &[pr(3, "bob/dots", json!({}))]);
    let inbox = app.poll_inbox().unwrap();

    let none = project(&inbox, "No Project");
    let prs: Vec<(u64, &str)> =
        none.groups.iter().flat_map(|g| &g.prs).map(|p| (p.number, p.account.as_str())).collect();
    assert_eq!(prs, [(3, "bob"), (1, "alice")], "bob refreshed, alice's last known PR stays");
    assert_eq!(inbox.poll_error.as_deref(), Some("search as alice: HTTP 502: Bad Gateway"));
    assert_eq!(app.inbox().unwrap().poll_error, None, "only a poll reports it");

    // With no account answering there is nothing new to show: the poll fails as a whole.
    h.gh_fixture_err("search-bob", "GH_TOKEN=gho_bob api graphql", "HTTP 502: Bad Gateway");
    let err = app.poll_inbox().unwrap_err();
    assert!(err.contains("search as alice") && err.contains("search as bob"), "{err}");
}

#[test]
fn a_repo_with_no_project_clone_or_inbox_pr_is_dropped_on_the_next_poll() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();
    search(&h, "alice", &[pr(1, "acme/web", json!({})), pr(2, "other/lib", json!({}))]);
    app.poll_inbox().unwrap();
    assert_eq!(app.repos().unwrap().len(), 2);

    search(&h, "alice", &[pr(1, "acme/web", json!({}))]);
    app.poll_inbox().unwrap();

    let repos: Vec<_> = app.repos().unwrap().into_iter().map(|r| r.name).collect();
    assert_eq!(repos, ["acme/web"]);
}

#[test]
fn an_untracked_repo_stays_out_of_the_inbox_until_added_again() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();
    search(&h, "alice", &[pr(1, "acme/web", json!({})), pr(2, "other/lib", json!({}))]);
    app.poll_inbox().unwrap();

    app.untrack_repo("other/lib").unwrap();
    let inbox = app.poll_inbox().unwrap();

    let numbers: Vec<u64> = project(&inbox, "No Project").groups.iter().flat_map(|g| &g.prs).map(|p| p.number).collect();
    assert_eq!(numbers, [1]);
    assert!(app.repos().unwrap().iter().all(|r| r.name != "other/lib"));
}

#[test]
fn the_sidebar_lists_projects_then_no_project_with_needs_my_review_counts_and_restores_the_selection() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    let oss = app.create_project("Oss", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    search(
        &h,
        "alice",
        &[
            pr(1, "acme/web", json!({ "reviewRequests": requested("alice") })),
            pr(2, "acme/web", json!({ "reviewRequests": requested("alice") })),
            pr(3, "other/lib", json!({ "reviewRequests": requested("alice") })),
            pr(4, "other/lib", json!({})),
        ],
    );

    let inbox = app.poll_inbox().unwrap();
    let sidebar: Vec<_> = inbox.projects.iter().map(|p| (p.id, p.name.as_str(), p.needs_review)).collect();
    assert_eq!(sidebar, [(Some(oss), "Oss", 0), (Some(work), "Work", 2), (None, "No Project", 1)]);
    assert_eq!(inbox.selected, Some(oss), "the first entry before anything was selected");

    app.select_project(None).unwrap();
    assert_eq!(h.app().inbox().unwrap().selected, None);
    app.select_project(Some(work)).unwrap();
    assert_eq!(h.app().inbox().unwrap().selected, Some(work));
    // A deleted Project falls back to the first entry.
    app.delete_project(work).unwrap();
    assert_eq!(h.app().inbox().unwrap().selected, Some(oss));
}

#[test]
fn at_startup_the_last_polled_data_shows_with_its_poll_time_before_any_gh_call() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    assert_eq!(h.app().inbox().unwrap().polled_at, None);
    search(&h, "alice", &[pr(1, "acme/web", json!({}))]);
    h.app().poll_inbox().unwrap();
    let calls = h.calls("gh").len();

    *h.now.lock().unwrap() += chrono::Duration::minutes(5);
    let app = h.app();
    let inbox = app.inbox().unwrap();
    assert_eq!(inbox.polled_at.as_deref(), Some("2026-10-18T09:00:00Z"));
    assert_eq!(groups(project(&inbox, "No Project")), [(Status::OtherInvolvement, vec![1])]);
    assert_eq!(h.calls("gh").len(), calls);

    // A failed poll keeps the old data; a good one replaces it.
    h.gh_fixture_err("search-alice", "GH_TOKEN=gho_alice api graphql", "HTTP 502: Bad Gateway\n");
    assert!(app.poll_inbox().unwrap_err().contains("502"));
    assert_eq!(app.inbox().unwrap(), inbox);
    std::fs::remove_file(h.path("fixtures/gh/search-alice.err")).unwrap();
    search(&h, "alice", &[pr(2, "acme/web", json!({}))]);
    let inbox = app.poll_inbox().unwrap();
    assert_eq!(inbox.polled_at.as_deref(), Some("2026-10-18T09:05:00Z"));
    assert_eq!(groups(project(&inbox, "No Project")), [(Status::OtherInvolvement, vec![2])]);
}

#[test]
fn a_search_with_partial_errors_still_shows_the_prs_it_returned() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    // gh exits 1 when the response carries `errors`, but prints the data on stdout.
    let mut body: Value = serde_json::from_str(&page(&[pr(1, "acme/web", json!({})), json!(null)])).unwrap();
    body["errors"] = json!([{ "type": "FORBIDDEN", "message": "Resource not accessible" }]);
    h.gh_fixture_err("search-alice", "GH_TOKEN=gho_alice api graphql", "gh: Resource not accessible\n");
    std::fs::write(h.path("fixtures/gh/search-alice.out"), body.to_string()).unwrap();

    let inbox = h.app().poll_inbox().unwrap();
    assert_eq!(groups(project(&inbox, "No Project")), [(Status::OtherInvolvement, vec![1])]);
}

#[test]
fn the_poll_interval_is_two_minutes_until_changed_in_settings() {
    let h = Harness::new();
    let app = h.app();
    assert_eq!(app.inbox().unwrap().poll_minutes, 2);
    app.set_poll_minutes(5).unwrap();
    assert_eq!(h.app().inbox().unwrap().poll_minutes, 5);
    assert!(app.set_poll_minutes(0).is_err());
}

/// Fields making a PR sit on `parent` by a same-repo chain (PR n's head branch is `b{n}`).
fn on(parent: u64, repo: &str) -> Value {
    json!({ "baseRefName": format!("b{parent}"), "baseRef": { "associatedPullRequests": { "nodes": [{
        "id": format!("PR_{repo}_{parent}"), "number": parent,
        "url": format!("https://github.com/{repo}/pull/{parent}"), "headRefOid": "abc"
    }] } } })
}

/// Merges JSON objects, later keys winning.
fn with(parts: &[Value]) -> Value {
    let mut out = json!({});
    for p in parts {
        for (k, v) in p.as_object().unwrap() {
            out[k] = v.clone();
        }
    }
    out
}

/// (depth, PR number, ghost)
type Line = (usize, u64, bool);

/// The rows of each shown group.
fn trees(p: &InboxProject) -> Vec<(Status, Vec<Line>)> {
    p.groups
        .iter()
        .map(|g| {
            let rows = g.rows.iter().map(|r| match &r.ghost {
                Some(ghost) => (r.depth, ghost.number, true),
                None => (r.depth, g.prs.iter().find(|pr| pr.id == r.id).unwrap().number, false),
            });
            (g.status, rows.collect())
        })
        .collect()
}

#[test]
fn a_same_repo_chain_shows_once_as_a_tree_in_its_most_urgent_members_group() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let web = "acme/web";
    search(
        &h,
        "alice",
        &[
            pr(1, web, json!({})),
            pr(2, web, on(1, web)),
            // The most urgent member pulls the whole Stack into Needs my review.
            pr(3, web, with(&[on(2, web), json!({ "reviewRequests": requested("alice") })])),
            pr(4, web, json!({})),
        ],
    );

    let inbox = h.app().poll_inbox().unwrap();

    let none = project(&inbox, "No Project");
    assert_eq!(
        trees(none),
        [
            (Status::NeedsMyReview, vec![(0, 1, false), (1, 2, false), (2, 3, false)]),
            (Status::OtherInvolvement, vec![(0, 4, false)]),
        ]
    );
    // Each row keeps its own state: only #3 counts as needing my review.
    assert_eq!(none.needs_review, 1);
}

#[test]
fn a_parent_outside_the_inbox_is_a_ghost_row_and_a_stack_may_branch() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let web = "acme/web";
    search(
        &h,
        "alice",
        &[
            // Two children on #9, which isn't in the Inbox; lowest number first.
            pr(6, web, on(9, web)),
            pr(5, web, on(9, web)),
            pr(7, web, on(5, web)),
            // A fork PR's base is not a chain, even when a same-named head exists.
            pr(8, web, with(&[on(5, web), json!({ "isCrossRepository": true })])),
        ],
    );

    let inbox = h.app().poll_inbox().unwrap();

    let none = project(&inbox, "No Project");
    assert_eq!(
        trees(none),
        [(Status::OtherInvolvement, vec![(0, 8, false), (0, 9, true), (1, 5, false), (2, 7, false), (1, 6, false)])]
    );
    let ghost = none.groups[0].rows[1].ghost.as_ref().unwrap();
    assert_eq!(ghost.url, "https://github.com/acme/web/pull/9");
}

#[test]
fn native_stack_data_wins_over_the_chain() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let web = "acme/web";
    let entry = |n: u64, position: u64, state: &str| {
        json!({ "position": position, "pullRequest": {
            "id": format!("PR_{web}_{n}"), "number": n, "state": state, "isDraft": false,
            "headRefName": format!("b{n}"), "baseRefName": "main", "headRefOid": "abc",
            "url": format!("https://github.com/{web}/pull/{n}")
        } })
    };
    // Native order: #19 (merged) at the bottom, then #20 and #21 (not in the Inbox), #22, #23.
    let stack = json!({ "number": 1, "size": 5, "baseRefName": "main", "entries": { "nodes": [
        entry(19, 1, "MERGED"), entry(20, 2, "OPEN"), entry(21, 3, "OPEN"), entry(22, 4, "OPEN"), entry(23, 5, "OPEN")
    ] } });
    let native = |position: u64| json!({ "stack": stack, "stackEntry": { "position": position } });
    search(
        &h,
        "alice",
        &[
            // Its branch base says #30, but the native Stack says #21.
            pr(22, web, with(&[on(30, web), native(4)])),
            pr(23, web, native(5)),
            pr(30, web, json!({})),
        ],
    );

    let inbox = h.app().poll_inbox().unwrap();

    assert_eq!(
        trees(project(&inbox, "No Project")),
        [(
            Status::OtherInvolvement,
            vec![(0, 30, false), (0, 20, true), (1, 21, true), (2, 22, false), (3, 23, false)]
        )]
    );
}

fn row(inbox: &Inbox, number: u64) -> &lgtm_core::Pr {
    inbox.projects.iter().flat_map(|p| &p.groups).flat_map(|g| &g.prs).find(|pr| pr.number == number).unwrap()
}

#[test]
fn each_row_gets_an_s_m_l_size_chip_from_its_changed_lines() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let lines = |n, adds: u64, dels: u64| pr(n, "acme/web", json!({ "additions": adds, "deletions": dels }));
    search(&h, "alice", &[lines(1, 90, 9), lines(2, 50, 50), lines(3, 400, 99), lines(4, 0, 500), lines(5, 0, 0)]);

    let inbox = h.app().poll_inbox().unwrap();

    let sizes: Vec<_> = (1..=5).map(|n| row(&inbox, n).size).collect();
    assert_eq!(sizes, [Some(Size::S), Some(Size::M), Some(Size::M), Some(Size::L), Some(Size::S)]);
    // The cached Inbox shown at startup carries them too.
    assert_eq!(row(&h.app().inbox().unwrap(), 4).size, Some(Size::L));
}

#[test]
fn hovering_ci_lists_the_failing_checks_fetched_as_the_account_that_reached_the_pr() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    search(&h, "alice", &[]);
    search(&h, "bob", &[pr(1, "bob/dots", json!({ "statusCheckRollup": { "state": "FAILURE" } }))]);
    let app = h.app();
    app.poll_inbox().unwrap();
    let contexts = json!({ "data": { "node": { "statusCheckRollup": { "contexts": { "nodes": [
        { "__typename": "CheckRun", "name": "test", "conclusion": "FAILURE", "status": "COMPLETED", "detailsUrl": "https://ci/test" },
        { "__typename": "CheckRun", "name": "lint", "conclusion": "SUCCESS", "status": "COMPLETED", "detailsUrl": null },
        { "__typename": "CheckRun", "name": "e2e", "conclusion": "TIMED_OUT", "status": "COMPLETED", "detailsUrl": null },
        { "__typename": "CheckRun", "name": "build", "conclusion": null, "status": "IN_PROGRESS", "detailsUrl": null },
        { "__typename": "StatusContext", "context": "ci/legacy", "state": "ERROR", "targetUrl": "https://ci/legacy" },
        { "__typename": "StatusContext", "context": "ci/ok", "state": "SUCCESS", "targetUrl": null }
    ] } } } } });
    // Matches only the checks query, as bob: the search fixture for bob would match first otherwise.
    std::fs::remove_file(h.path("fixtures/gh/search-bob.match")).unwrap();
    h.gh_fixture("checks-bob", "GH_TOKEN=gho_bob api graphql", &contexts.to_string());

    let failing = app.failing_checks("PR_bob/dots_1").unwrap();

    let names: Vec<_> = failing.iter().map(|c| (c.name.as_str(), c.url.as_deref())).collect();
    assert_eq!(names, [("test", Some("https://ci/test")), ("e2e", None), ("ci/legacy", Some("https://ci/legacy"))]);
    assert!(h.calls("gh").last().unwrap().contains("id=PR_bob/dots_1"));
    assert!(app.failing_checks("PR_unknown").is_err(), "only PRs in the Inbox");
    assert!(h.gh_writes().is_empty());
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS opens through /usr/bin/open by full path: no fake can stand in")]
fn a_pr_opens_on_github_in_the_default_browser() {
    let h = Harness::new();
    h.install_opener();
    h.gh_accounts(&[("alice", true)]);
    search(&h, "alice", &[pr(7, "acme/web", json!({}))]);
    let app = h.app();
    app.poll_inbox().unwrap();

    app.open_on_github("PR_acme/web_7").unwrap();

    // The opener runs detached; give it a moment.
    for _ in 0..100 {
        if !h.calls("opener").is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(h.calls("opener"), ["https://github.com/acme/web/pull/7"]);
    assert!(app.open_on_github("PR_unknown").is_err(), "only URLs of PRs in the Inbox");
    for bad in ["file:///etc/passwd", "javascript:alert(1)", "mailto:a@b.c", "https://", "-https://x.example", "not a url"] {
        assert!(app.open_url(bad).is_err(), "{bad} is refused");
    }
    assert_eq!(h.calls("opener").len(), 1);

    // Any http(s) page opens, not only GitHub's.
    app.open_url("https://docs.example/guide?x=1#y").unwrap();
    app.open_url("http://example.com/plain").unwrap();
    for _ in 0..100 {
        if h.calls("opener").len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut opened = h.calls("opener")[1..].to_vec();
    opened.sort();
    assert_eq!(opened, ["http://example.com/plain", "https://docs.example/guide?x=1#y"]);
}

/// A closing reference as the poll query returns it.
fn closing(repo: &str, n: u64, title: &str) -> Value {
    json!({ "number": n, "title": title, "state": "OPEN", "url": format!("https://github.com/{repo}/issues/{n}"),
        "repository": { "nameWithOwner": repo }, "labels": { "nodes": [{ "name": "bug", "color": "d73a4a" }] } })
}

/// Polls `nodes` as alice, then stops answering the search so later graphql calls need their own fixture.
fn polled(h: &Harness, nodes: &[Value]) -> lgtm_core::App {
    h.gh_accounts(&[("alice", true)]);
    search(h, "alice", nodes);
    let app = h.app();
    app.poll_inbox().unwrap();
    std::fs::remove_file(h.path("fixtures/gh/search-alice.match")).unwrap();
    app
}

/// (repo, number, title) of each linked Issue.
fn linked(app: &lgtm_core::App, id: &str) -> Vec<(String, u64, String)> {
    let issues = app.linked_issues(id).unwrap();
    issues.into_iter().map(|i| (i.repository.name_with_owner, i.number, i.title)).collect()
}

/// Fields giving a PR's repo a default branch.
fn default_branch(repo: &str) -> Value {
    json!({ "repository": { "nameWithOwner": repo, "defaultBranchRef": { "name": "main" } } })
}

#[test]
fn a_pr_on_the_default_branch_links_github_s_closing_references_without_another_call() {
    let h = Harness::new();
    let web = "acme/web";
    let refs = json!({ "closingIssuesReferences": { "nodes": [closing(web, 12, "Login breaks")] } });
    let app = polled(&h, &[pr(1, web, with(&[default_branch(web), refs]))]);
    let calls = h.calls("gh").len();

    assert_eq!(linked(&app, "PR_acme/web_1"), [(web.to_owned(), 12, "Login breaks".to_owned())]);
    assert_eq!(h.calls("gh").len(), calls, "GitHub scans the body itself for default-branch PRs");
    assert!(app.linked_issues("PR_unknown").is_err());
}

#[test]
fn a_pr_on_another_branch_also_links_the_issues_its_body_closes_by_keyword() {
    let h = Harness::new();
    let web = "acme/web";
    let refs = json!({ "closingIssuesReferences": { "nodes": [closing(web, 12, "Login breaks")] } });
    let app = polled(&h, &[pr(2, web, with(&[on(1, web), default_branch(web), refs]))]);
    let body = "Part of the login work.\n\nFixes #12, closes: acme/api#3\r\nRESOLVES https://github.com/acme/web/issues/14.\n\
                Mentions #15 and prefixes #16 (closesx #17), suffix fixed #18x, fixes #99";
    h.gh_fixture("0-body", "on PullRequest { body }", &json!({ "data": { "node": { "body": body } } }).to_string());
    let issue = |n: u64, repo: &str, title: &str| json!({ "issue": closing(repo, n, title) });
    // #99 is a PR, not an Issue: GitHub answers null for it.
    let answer = json!({ "data": {
        "i0": issue(3, "acme/api", "Token expiry"), "i1": issue(14, web, "Session lost"), "i2": { "issue": null }
    } });
    h.gh_fixture("0-issues", "issue(number:", &answer.to_string());

    assert_eq!(
        linked(&app, "PR_acme/web_2"),
        [
            (web.to_owned(), 12, "Login breaks".to_owned()),
            ("acme/api".to_owned(), 3, "Token expiry".to_owned()),
            (web.to_owned(), 14, "Session lost".to_owned()),
        ]
    );
    let asked = h.calls("gh").into_iter().find(|c| c.contains("issue(number:")).unwrap();
    for wanted in ["owner: \"acme\", name: \"api\") { issue(number: 3)", "name: \"web\") { issue(number: 14)", "issue(number: 99)"] {
        assert!(asked.contains(wanted), "{wanted} in {asked}");
    }
    for unwanted in ["number: 12)", "number: 15)", "number: 16)", "number: 17)", "number: 18)"] {
        assert!(!asked.contains(unwanted), "{unwanted} in {asked}");
    }
    assert!(h.gh_writes().is_empty());
}

#[test]
fn an_issue_peek_loads_its_body_only_when_opened_as_the_account_that_reached_the_pr() {
    let h = Harness::new();
    let web = "acme/web";
    let refs = json!({ "closingIssuesReferences": { "nodes": [closing("acme/api", 3, "Token expiry")] } });
    let app = polled(&h, &[pr(1, web, with(&[default_branch(web), refs]))]);
    app.linked_issues("PR_acme/web_1").unwrap();
    assert!(!h.calls("gh").iter().any(|c| c.contains("body")), "chips never load a body");
    let issue = json!({ "data": { "repository": { "issue": {
        "number": 3, "title": "Token expiry", "state": "CLOSED", "url": "https://github.com/acme/api/issues/3",
        "labels": { "nodes": [{ "name": "bug", "color": "d73a4a" }] },
        "assignees": { "nodes": [{ "login": "carol" }] },
        "body": "one\ntwo\n\nfour\nfive\nsix\nseven"
    } } } });
    h.gh_fixture("0-peek", "GH_TOKEN=gho_alice api graphql", &issue.to_string());

    let peek = app.issue_peek("PR_acme/web_1", "acme/api", 3).unwrap();

    assert_eq!((peek.title.as_str(), peek.state.as_str()), ("Token expiry", "CLOSED"));
    assert_eq!(peek.labels[0].name, "bug");
    assert_eq!(peek.assignees, ["carol"]);
    assert_eq!((peek.body.as_str(), peek.more), ("one\ntwo\n\nfour\nfive", true));
    let asked = h.calls("gh").last().unwrap().clone();
    assert!(asked.contains("owner=acme") && asked.contains("name=api") && asked.contains("n=3"), "{asked}");
    assert!(app.issue_peek("PR_unknown", "acme/api", 3).is_err(), "only for PRs in the Inbox");
    assert!(h.gh_writes().is_empty());
}

/// (number, opens in the app) of a Stack line link.
fn link(l: &lgtm_core::StackLink) -> (u64, bool) {
    (l.number, l.pr.is_some())
}

#[test]
fn the_stack_line_links_the_parent_and_children_lowest_number_first_and_ghosts_open_on_github() {
    let h = Harness::new();
    let web = "acme/web";
    let entry = |n: u64, position: u64| {
        json!({ "position": position, "pullRequest": {
            "id": format!("PR_{web}_{n}"), "number": n, "state": "OPEN", "isDraft": false,
            "headRefName": format!("b{n}"), "baseRefName": "main", "headRefOid": "abc",
            "url": format!("https://github.com/{web}/pull/{n}")
        } })
    };
    let stack = json!({ "number": 1, "size": 2, "baseRefName": "main", "entries": { "nodes": [entry(20, 1), entry(21, 2)] } });
    let app = polled(
        &h,
        &[
            pr(8, web, on(5, web)),
            pr(5, web, on(9, web)),
            pr(7, web, on(5, web)),
            pr(6, web, on(7, web)),
            // A native Stack's child outside the Inbox is a ghost too.
            pr(20, web, json!({ "stack": stack, "stackEntry": { "position": 1 } })),
            pr(30, web, json!({})),
        ],
    );

    let five = app.pr_stack("PR_acme/web_5").unwrap();
    assert_eq!(five.parent.as_ref().map(link), Some((9, false)));
    assert_eq!(five.parent.unwrap().url, "https://github.com/acme/web/pull/9");
    assert_eq!(five.children.iter().map(link).collect::<Vec<_>>(), [(7, true), (8, true)]);
    let seven = app.pr_stack("PR_acme/web_7").unwrap();
    assert_eq!(seven.parent.as_ref().map(link), Some((5, true)));
    assert_eq!(seven.parent.unwrap().pr.unwrap().title, "PR 5");
    assert_eq!(seven.children.iter().map(link).collect::<Vec<_>>(), [(6, true)]);
    let twenty = app.pr_stack("PR_acme/web_20").unwrap();
    assert_eq!((twenty.parent, twenty.children.iter().map(link).collect::<Vec<_>>()), (None, vec![(21, false)]));
    let alone = app.pr_stack("PR_acme/web_30").unwrap();
    assert_eq!((alone.parent, alone.children.len()), (None, 0));
    assert!(app.pr_stack("PR_unknown").is_err());
}
