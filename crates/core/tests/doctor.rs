mod support;

use lgtm_core::{Check, LoginKind};
use support::Harness;

fn check(checks: &[Check], name: &str) -> Check {
    checks
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no {name} check in {checks:?}"))
        .clone()
}

#[test]
fn git_older_than_the_minimum_fails_and_names_the_fix() {
    let h = Harness::new();
    h.install_fake("git");
    std::fs::write(h.path("fixtures/git.version"), "2.17.1").unwrap();

    let git = check(&h.app().doctor(), "git");

    assert!(!git.ok);
    assert!(git.detail.contains("2.17.1"), "{}", git.detail);
    assert!(git.fix.unwrap().contains("Upgrade git"));
}

#[test]
fn a_new_enough_git_passes() {
    let h = Harness::new();
    h.install_fake("git");
    std::fs::write(h.path("fixtures/git.version"), "2.43.0").unwrap();

    let git = check(&h.app().doctor(), "git");

    assert!(git.ok, "{}", git.detail);
    assert_eq!(git.fix, None);
    let calls = h.calls("git");
    assert!(calls[0].starts_with(&h.git_prefix()) && calls[0].ends_with("--version"), "{calls:?}");
}

#[test]
fn there_is_no_default_repos_folder() {
    let h = Harness::new();
    std::fs::create_dir(h.home().join("Projects")).unwrap();
    let app = h.app();

    assert!(app.repos_folders().unwrap().is_empty());
    let none = check(&app.doctor(), "Repos folders");
    assert!(none.ok, "a Repos folder is optional: {none:?}");
    assert!(none.detail.contains("none"), "{}", none.detail);
}

#[test]
fn each_missing_repos_folder_is_named() {
    let h = Harness::new();
    let here = h.path("code");
    std::fs::create_dir(&here).unwrap();
    let app = h.app();
    let roots = serde_json::json!([here, h.path("gone")]).to_string();
    app.set_setting("scan_roots", &roots).unwrap();

    let roots = check(&app.doctor(), "Repos folders");

    assert!(!roots.ok);
    assert!(roots.detail.ends_with(&format!("{}gone", std::path::MAIN_SEPARATOR)), "{}", roots.detail);
}

#[test]
fn an_anthropic_api_key_is_information_not_a_failure() {
    let h = Harness::new();
    h.claude_logged_in_with("api_key", "firstParty");

    let app = h.app_with(|c| c.anthropic_api_key = true);
    let key = check(&app.doctor(), "ANTHROPIC_API_KEY");

    assert!(key.ok, "{key:?}");
    assert!(key.fix.is_none());
    assert!(key.detail.contains("API key"), "{}", key.detail);

    let unset = check(&h.app().doctor(), "ANTHROPIC_API_KEY");
    assert!(unset.ok);
}

#[test]
fn the_doctor_names_the_login_kind() {
    let h = Harness::new();
    let app = h.app();
    for (method, provider, kind, words) in [
        ("claude.ai", "firstParty", LoginKind::Subscription, "subscription"),
        ("api_key", "firstParty", LoginKind::ApiKey, "API key"),
        ("third_party", "bedrock", LoginKind::Bedrock, "Bedrock"),
        ("third_party", "vertex", LoginKind::Vertex, "Vertex"),
        ("oauth_token", "firstParty", LoginKind::Other, "oauth_token"),
    ] {
        h.claude_logged_in_with(method, provider);

        let login = check(&app.doctor(), "claude login");

        assert!(login.ok, "{login:?}");
        assert!(login.detail.contains(words), "{method}: {}", login.detail);
        assert_eq!(app.login_kind(), Some(kind));
    }
    std::fs::remove_file(h.path("fixtures/claude.auth")).unwrap();
    assert_eq!(app.login_kind(), None, "logged out has no kind");
}

#[test]
fn setup_shows_until_it_is_finished() {
    let h = Harness::new();
    assert!(h.app().first_launch().unwrap());
    assert!(h.app().first_launch().unwrap(), "quitting mid-setup shows it again");
    h.app().finish_setup().unwrap();
    assert!(!h.app().first_launch().unwrap());
}

#[test]
fn diagrams_need_no_python_or_installed_skill() {
    let h = Harness::new();

    let checks = h.app().doctor();

    assert!(!checks.iter().any(|c| ["python", "diagram", "skill"].iter().any(|n| c.name.contains(n))), "{checks:?}");
}

#[test]
fn claude_logged_out_names_the_login_command() {
    let h = Harness::new();

    let login = check(&h.app().doctor(), "claude login");

    assert!(!login.ok);
    assert!(login.fix.unwrap().contains("claude auth login"));
    assert!(h.calls("claude").contains(&"auth status".to_owned()));
}

#[test]
fn claude_logged_in_passes() {
    let h = Harness::new();
    h.claude_logged_in();

    assert!(check(&h.app().doctor(), "claude login").ok);
}

#[test]
fn the_claude_checks_alone_say_why_reviews_and_chat_are_unavailable() {
    let h = Harness::new();
    let app = h.app();

    let out = app.claude_checks();
    assert_eq!(out.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["claude", "claude login"]);
    assert!(out[1].fix.as_deref().unwrap().contains("claude auth login"), "logged out: {out:?}");

    h.claude_version("2.1.0 (Claude Code)");
    h.claude_logged_in();
    assert!(app.claude_checks().iter().all(|c| c.ok));

    h.uninstall_fake("claude");
    let missing = app.claude_checks();
    assert!(!missing[0].ok && missing[0].fix.as_deref().unwrap().contains("Install claude"), "{missing:?}");
}

#[test]
fn a_failed_login_shell_lookup_is_named_with_its_shell_and_reason_and_no_reinstall_advice() {
    let h = Harness::new();
    h.uninstall_fake("claude");
    let app = h.app_with(|c| c.login_shell_failure = Some(("/bin/zsh".into(), "took over 5 s".into())));

    let checks = app.doctor();
    let path = check(&checks, "PATH");
    assert!(!path.ok && !path.blocks);
    assert_eq!(path.detail, "login shell /bin/zsh took over 5 s, so lgtm uses the PATH it was started with");
    // The claude checks show the missing tool without the PATH line: it carries the reason itself.
    let claude = check(&app.claude_checks(), "claude");
    assert_eq!(claude.detail, "claude not found on PATH: login shell /bin/zsh took over 5 s");
    assert_eq!(check(&checks, "claude").detail, claude.detail);
    for failed in [claude, path] {
        let fix = failed.fix.clone().unwrap();
        assert!(fix.contains("`/bin/zsh -ilc exit`") && fix.contains("startup files"), "{failed:?}");
        assert!(!fix.contains("Install"), "{fix}");
    }

    // A lookup that worked adds no line.
    assert!(h.app().doctor().iter().all(|c| c.name != "PATH"));
}

#[test]
fn a_broken_gh_account_names_its_login_command() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[("work", true), ("oss", false)]);
    h.gh_fixture_err("user-oss", "GH_TOKEN=gho_oss api user", "HTTP 401: Bad credentials\n");

    let checks = h.app().doctor();

    assert_eq!(check(&checks, "gh account work").fix, None);
    let oss = check(&checks, "gh account oss");
    assert!(!oss.ok);
    assert!(oss.fix.unwrap().contains("gh auth login -h github.com -w` in a terminal and sign in as oss"));
}

#[test]
fn a_gh_that_ignores_the_token_is_not_blamed_on_login() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[("work", true), ("oss", false)]);
    h.gh_fixture("user-oss", "GH_TOKEN=gho_oss api user", "work\n");

    let oss = check(&h.app().doctor(), "gh account oss");

    assert!(!oss.ok);
    assert!(oss.fix.unwrap().contains("replaces the GH_TOKEN"));
}

#[test]
fn a_gh_too_old_for_json_auth_status_says_to_upgrade() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.78.0 (2025-08-21)\n");
    h.gh_accounts(&[("work", true)]);

    let checks = h.app().doctor();
    let gh = check(&checks, "gh");

    assert!(!gh.ok && gh.blocks);
    assert!(gh.fix.unwrap().contains("2.81"));
    assert!(checks.iter().all(|c| !c.name.starts_with("gh account")), "{checks:?}");
}

#[test]
fn gh_with_no_accounts_says_to_log_in() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[]);

    let accounts = check(&h.app().doctor(), "gh accounts");

    assert!(!accounts.ok);
    assert!(accounts.fix.unwrap().contains("gh auth login"));
}

#[test]
fn a_cmd_shim_in_place_of_claude_points_to_the_native_installer() {
    let h = Harness::new();
    h.uninstall_fake("claude");
    // What `npm install -g` leaves on Windows: a shim the app cannot start directly.
    std::fs::write(h.path("bin/claude.cmd"), "@echo off\r\n").unwrap();

    let claude = check(&h.app().doctor(), "claude");

    assert!(!claude.ok);
    assert!(claude.detail.contains("claude.cmd"), "{}", claude.detail);
    assert!(claude.fix.unwrap().contains("native installer"));
}

fn blocked(checks: &[Check]) -> bool {
    checks.iter().any(|c| c.blocks)
}

#[test]
fn only_a_failed_gh_blocks_the_app() {
    let h = Harness::new();
    let app = h.app();

    // The harness's gh has no --version fixture: gh is broken. claude is logged out too.
    let checks = app.doctor();
    assert!(check(&checks, "gh").blocks);
    assert!(!check(&checks, "claude login").blocks, "a logged-out claude is a warning");
    assert!(blocked(&app.gh_checks()));

    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    h.gh_accounts(&[]);
    assert!(check(&app.gh_checks(), "gh accounts").blocks, "gh with no login blocks");

    h.gh_accounts(&[("work", true), ("oss", false)]);
    h.gh_fixture_err("user-oss", "GH_TOKEN=gho_oss api user", "HTTP 401: Bad credentials\n");
    let checks = app.gh_checks();
    assert!(!check(&checks, "gh account oss").ok);
    assert!(!blocked(&checks), "one working account is enough: {checks:?}");
    assert!(checks.iter().all(|c| c.name.starts_with("gh")), "{checks:?}");

    h.gh_fixture_err("user-work", "GH_TOKEN=gho_work api user", "HTTP 401: Bad credentials\n");
    assert!(blocked(&app.gh_checks()), "no working account blocks");
}

