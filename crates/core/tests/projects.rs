mod support;

use lgtm_core::{Account, Project};
use support::Harness;

fn account(login: &str, active: bool) -> Account {
    Account { login: login.into(), active, ok: true }
}

#[test]
fn accounts_come_from_gh_auth_status_every_time() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    let app = h.app();

    assert_eq!(app.accounts().unwrap(), [account("alice", true), account("bob", false)]);

    h.gh_accounts(&[("bob", true)]);
    assert_eq!(app.accounts().unwrap(), [account("bob", true)], "re-read, not cached");
    assert!(h.gh_tokens().iter().all(String::is_empty), "discovery runs without a token");
}

fn project(id: i64, name: &str, account: &str, available: bool) -> Project {
    Project { id, name: name.into(), account: account.into(), account_available: available }
}

#[test]
fn projects_are_created_renamed_moved_between_accounts_and_deleted() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    let app = h.app();

    let work = app.create_project("Work", "bob").unwrap();
    let oss = app.create_project("OSS", "alice").unwrap();
    app.rename_project(work, "Day job").unwrap();
    app.set_project_account(work, "alice").unwrap();
    drop(app);

    let app = h.app();
    assert_eq!(
        app.projects().unwrap(),
        [project(work, "Day job", "alice", true), project(oss, "OSS", "alice", true)]
    );
    app.delete_project(oss).unwrap();
    assert_eq!(app.projects().unwrap(), [project(work, "Day job", "alice", true)]);
}

#[test]
fn a_project_whose_account_logged_out_is_kept_and_marked_unavailable() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    let app = h.app();
    let work = app.create_project("Work", "bob").unwrap();

    h.gh_accounts(&[("alice", true)]);

    assert_eq!(app.projects().unwrap(), [project(work, "Work", "bob", false)]);
    // Fixing it means picking a logged-in account.
    app.set_project_account(work, "alice").unwrap();
    assert_eq!(app.projects().unwrap(), [project(work, "Work", "alice", true)]);
}

#[test]
fn doctor_checks_each_account_as_itself_with_a_per_call_token() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    // bob's stored token is rejected; gh echoes it back on stderr.
    h.gh_fixture_err("user-bob", "GH_TOKEN=gho_bob api user", "HTTP 401: Bad credentials (gho_bob)\n");

    let checks = h.app().doctor();

    let check = |name: &str| checks.iter().find(|c| c.name == name).unwrap().clone();
    assert!(check("gh account alice").ok, "{}", check("gh account alice").detail);
    let bob = check("gh account bob");
    assert!(!bob.ok);
    assert!(!bob.detail.contains("gho_bob"), "{}", bob.detail);

    let calls = h.calls("gh");
    let tokens = h.gh_tokens();
    let as_user: Vec<_> = calls
        .iter()
        .zip(&tokens)
        .filter(|(args, _)| args.starts_with("api user"))
        .map(|(_, token)| token.as_str())
        .collect();
    assert_eq!(as_user, ["gho_alice", "gho_bob"]);
    assert!(calls.iter().all(|c| !c.contains("auth switch")));
    let log = std::fs::read_to_string(h.log_dir().join("2026-10-18.log")).unwrap();
    assert!(log.contains("Bad credentials") && !log.contains("gho_bob"), "{log}");
}

#[test]
fn an_account_that_is_not_logged_in_never_falls_back_to_another() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[("alice", true), ("bob", false)]);
    // bob shows in the status but his token can no longer be read.
    h.gh_fixture_err("token-bob", "auth token --hostname github.com --user bob", "no oauth token found for bob\n");

    let checks = h.app().doctor();

    let bob = checks.iter().find(|c| c.name == "gh account bob").unwrap();
    assert!(!bob.ok);
    assert!(bob.detail.contains("gh auth login"), "{}", bob.detail);
    let api_calls = h.calls("gh").iter().filter(|c| c.starts_with("api ")).count();
    assert_eq!(api_calls, 1, "only alice's own check reached the API");
}

#[test]
fn a_project_needs_a_name_and_a_logged_in_account() {
    let h = Harness::new();
    h.gh_accounts(&[("alice", true)]);
    let app = h.app();

    assert!(app.create_project("  ", "alice").is_err());
    assert!(app.create_project("Work", "mallory").unwrap_err().contains("mallory"));
    let work = app.create_project("Work", "alice").unwrap();
    assert!(app.create_project("Work", "alice").is_err(), "names are unique");
    assert!(app.set_project_account(work, "mallory").is_err());
    assert!(app.rename_project(work, "").is_err());
    assert_eq!(app.projects().unwrap(), [project(work, "Work", "alice", true)]);
}
