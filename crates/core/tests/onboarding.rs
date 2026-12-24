mod support;

use chrono::{DateTime, Local, TimeZone, Utc};
use lgtm_core::App;
use support::Harness;

fn local(day: u32, hour: u32) -> DateTime<Utc> {
    Local.with_ymd_and_hms(2026, 7, day, hour, 30, 0).unwrap().to_utc()
}

fn next(app: &App, relevant: &[&str]) -> Option<String> {
    app.next_hint(&relevant.iter().map(|r| r.to_string()).collect::<Vec<_>>()).unwrap()
}

#[test]
fn hints_come_one_a_local_day_and_return_a_week_later_until_done() {
    let h = Harness::new();
    let app = h.app();
    let at = |day, hour| *h.now.lock().unwrap() = local(day, hour);
    let all = ["diff-lines", "sections", "find-pr"];
    let is = |relevant: &[&str], want: Option<&str>| assert_eq!(next(&app, relevant).as_deref(), want);
    for old in ["inbox", "issues", "review", "chat"] {
        app.dismiss_hint(old).unwrap();
    }

    at(1, 0);
    is(&[], None);
    is(&all, Some("find-pr"));
    is(&["sections"], Some("sections"));
    app.hint_shown("find-pr").unwrap();
    at(1, 23);
    is(&all, Some("find-pr"));
    is(&["sections"], None);
    app.hint_shown("sections").unwrap();
    assert_eq!(next(&h.app(), &all).as_deref(), Some("find-pr"), "kept across a restart, and one a day");

    at(2, 0);
    app.hint_shown("find-pr").unwrap();
    is(&["find-pr"], None);
    is(&all, Some("sections"));
    app.hint_shown("sections").unwrap();
    app.dismiss_hint("sections").unwrap();
    is(&all, None);

    app.dismiss_hint("diff-lines").unwrap();
    at(7, 23);
    is(&all, None);
    at(8, 0);
    is(&all, Some("find-pr"));
    app.dismiss_hint("find-pr").unwrap();
    at(30, 12);
    is(&all, None);

    app.reset_hints().unwrap();
    is(&all, Some("find-pr"));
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
