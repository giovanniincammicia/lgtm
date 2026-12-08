//! Onboarding: one-time page hints, and the one-time first-Project notice.

mod support;

use support::Harness;

#[test]
fn a_dismissed_hint_stays_dismissed_until_hints_are_reset() {
    let h = Harness::new();
    let app = h.app();
    assert!(app.dismissed_hints().unwrap().is_empty());

    app.dismiss_hint("inbox").unwrap();
    app.dismiss_hint("chat").unwrap();
    app.dismiss_hint("inbox").unwrap();
    assert_eq!(h.app().dismissed_hints().unwrap(), ["chat", "inbox"], "kept across a restart, once each");

    app.reset_hints().unwrap();
    assert!(app.dismissed_hints().unwrap().is_empty());
}

#[test]
fn the_first_project_notice_shows_once_two_ungrouped_repos_exist_until_dismissed() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();
    app.set_up_repo("acme/web", None, None, false).unwrap();
    assert!(app.first_project_notice().unwrap().is_empty(), "one repo is not enough");

    app.set_up_repo("acme/api", None, None, false).unwrap();
    assert_eq!(app.first_project_notice().unwrap(), ["acme/api", "acme/web"], "names the repos to tick");

    app.dismiss_first_project_notice().unwrap();
    assert!(h.app().first_project_notice().unwrap().is_empty(), "never again, even after a restart");
}

#[test]
fn the_first_project_notice_never_shows_once_a_repo_is_in_a_project() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();
    app.set_up_repo("acme/web", None, None, false).unwrap();
    app.set_up_repo("acme/api", None, None, false).unwrap();
    app.set_up_repo("acme/new", None, None, false).unwrap();
    h.gh_fixture("reach", "GH_TOKEN=gho_alice api repos/acme/new ", "acme/new\n");
    let work = app.create_project("Work", "alice").unwrap();
    app.move_repo("acme/new", Some(work)).unwrap();

    assert!(app.first_project_notice().unwrap().is_empty());
}
