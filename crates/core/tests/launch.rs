mod support;

use std::{path::PathBuf, time::Duration};

use lgtm_core::App;
use support::{Harness, remote::git};

/// An App with repo acme/web, its clone at `<root>/My Projects/web` linked; the system opener is faked.
fn linked(h: &Harness) -> (App, PathBuf) {
    support::agent_session_env();
    h.install_opener();
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    let clone = h.path("My Projects/web");
    std::fs::create_dir_all(&clone).unwrap();
    git(&clone, &["init", "-q"]);
    git(&clone, &["remote", "add", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &clone).unwrap();
    (app, clone)
}

/// Waits for a detached fake to record its call.
fn calls(h: &Harness, fake: &str, n: usize) -> Vec<String> {
    for _ in 0..100 {
        if h.calls(fake).len() >= n {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    h.calls(fake)
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS opens through /usr/bin/open by full path: no fake can stand in")]
fn triage_opens_the_desktop_app_prefilled_in_the_linked_clone_by_default() {
    let h = Harness::new();
    let (app, clone) = linked(&h);

    app.save_prompt("triage_issue", "Triage #{{issue}}: {{labels}}").unwrap();

    let launch = app.triage("acme/web", Some(12)).unwrap();

    let folder = encoded(&clone);
    assert_eq!(
        calls(&h, "opener", 1),
        [format!("claude://code/new?q=Triage%20%2312%3A%20%60bug%60%2C%20%60enhancement%60&folder={folder}")]
    );
    assert_eq!(launch.via, "desktop");
    assert_eq!(launch.command, claude_in(&clone, "Triage #12: `bug`, `enhancement`"));
    assert!(h.claude_spawns().is_empty(), "claude itself is not started");
}

/// `path` percent-encoded as the links carry it (the temp folders here need no more than this).
fn encoded(path: &std::path::Path) -> String {
    let s = path.display().to_string();
    s.replace('/', "%2F").replace('\\', "%5C").replace(':', "%3A").replace(' ', "%20")
}

/// The copied command that runs `claude '<prompt>'` (no quotes in it) from `dir` in this OS's shell.
fn claude_in(dir: &std::path::Path, prompt: &str) -> String {
    let dir = dir.display();
    if cfg!(windows) {
        format!("cd -LiteralPath '{dir}'; if ($?) {{ & {{ $PSNativeCommandArgumentPassing = 'Legacy'; claude '{prompt}' }} }}")
    } else {
        format!("cd '{dir}' && claude '{prompt}'")
    }
}

/// The terminal launch: the discovered `claude` with the CLI link, in the clone, without
/// another agent session's markers but with the user's provider settings.
fn assert_terminal(h: &Harness, clone: &std::path::Path, q: &str) {
    let spawns = (0..100)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(20));
            h.claude_spawns()
        })
        .find(|s| !s.is_empty())
        .unwrap();
    let cwd = encoded(clone);
    assert_eq!(spawns[0].argv, ["--handle-uri".to_string(), format!("claude-cli://open?cwd={cwd}&q={q}")]);
    assert_eq!(spawns[0].cwd, clone);
    let env = &spawns[0].env;
    for (k, _) in support::SESSION_MARKERS {
        assert!(!env.iter().any(|e| e.starts_with(&format!("{k}="))), "{k} leaked: {env:?}");
    }
    for (k, v) in support::PROVIDER_ENV {
        assert!(env.contains(&format!("{k}={v}")), "{k} dropped: {env:?}");
    }
}

#[test]
fn triage_new_runs_in_the_terminal_when_the_setting_says_so_never_through_xdg_open() {
    let h = Harness::new();
    let (app, clone) = linked(&h);
    app.set_triage_target("terminal").unwrap();
    assert!(app.set_triage_target("browser").is_err());
    app.set_lanes(None, Some(vec!["needs-info".into()])).unwrap();
    app.save_prompt("triage_queue", "Queue {{labels}}").unwrap();

    let launch = app.triage("acme/web", None).unwrap();

    assert_eq!(launch.via, "terminal");
    assert_terminal(&h, &clone, "Queue%20%60needs-info%60");
    assert!(h.calls("opener").is_empty());
    assert_eq!(
        app.triage_command("acme/web", None).unwrap(),
        claude_in(&clone, "Queue `needs-info`")
    );
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS opens through /usr/bin/open by full path: no fake can stand in")]
fn a_failing_desktop_link_falls_back_to_the_terminal() {
    let h = Harness::new();
    let (app, clone) = linked(&h);
    h.opener_fails();

    app.save_prompt("triage_issue", "Triage #{{issue}}").unwrap();
    let launch = app.triage("acme/web", Some(3)).unwrap();

    assert_eq!(launch.via, "terminal");
    assert_eq!(h.calls("opener").len(), 1, "the desktop link was tried first");
    assert_terminal(&h, &clone, "Triage%20%233");
}

#[test]
fn when_the_desktop_link_and_the_terminal_link_both_fail_triage_degrades_to_the_copy_command() {
    let h = Harness::new();
    let (app, _) = linked(&h);
    h.opener_fails();
    std::fs::write(h.path("fixtures/claude.handle-uri.fail"), "").unwrap();

    let launch = app.triage("acme/web", Some(3)).unwrap();

    assert_eq!(launch.via, "copy");
    assert_eq!(launch.command, app.triage_command("acme/web", Some(3)).unwrap());
    assert_eq!(h.claude_spawns().len(), 1, "the terminal link was tried");
}

#[test]
fn a_repo_without_a_linked_clone_asks_for_one_and_nothing_starts() {
    let h = Harness::new();
    h.install_opener();
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let app = h.app();
    app.add_repo(app.create_project("Work", "alice").unwrap(), "acme/web").unwrap();

    let err = app.triage("acme/web", Some(1)).unwrap_err();

    assert!(err.contains("Link a clone"), "{err}");
    assert!(app.triage_command("acme/web", Some(1)).is_err());
    std::thread::sleep(Duration::from_millis(100));
    assert!(h.calls("opener").is_empty() && h.claude_spawns().is_empty());
}

#[test]
fn the_shipped_triage_prompts_need_no_plugin_and_name_the_lanes_in_use() {
    let h = Harness::new();
    let (app, clone) = linked(&h);

    let one = app.triage_command("acme/web", Some(12)).unwrap();
    let queue = app.triage_command("acme/web", None).unwrap();

    for command in [&one, &queue] {
        let prefix = claude_in(&clone, "");
        assert!(command.starts_with(prefix.split("''").next().unwrap()), "{command}");
        assert!(!command.contains("/mattpocock") && !command.contains("skills:"), "{command}");
        assert!(command.contains("`bug`, `enhancement`") && command.contains("gh label create"), "{command}");
    }
    assert!(one.contains("gh issue view 12"), "{one}");
}

#[test]
fn a_triage_prompt_over_the_link_cap_is_refused() {
    let h = Harness::new();
    let (app, _) = linked(&h);

    assert!(app.save_prompt("triage_issue", &"x".repeat(5_000)).is_err());
    assert!(!app.prompt("triage_issue").unwrap().edited);
    app.save_prompt("triage_queue", &format!("{} {{{{labels}}}}", "x".repeat(4_000))).unwrap();
    app.set_lanes(None, Some(vec!["y".repeat(1_000)])).unwrap();

    let err = app.triage("acme/web", None).unwrap_err();
    assert!(err.contains("5,000"), "{err}");
}

#[test]
fn saving_a_triage_prompt_checks_the_cap_with_the_longest_lanes_configured() {
    let h = Harness::new();
    let (app, _) = linked(&h);
    let work = app.projects().unwrap()[0].id;
    let template = format!("{} {{{{labels}}}}", "x".repeat(4_000));
    app.set_lanes(Some(work), Some(vec!["y".repeat(1_000)])).unwrap();

    let err = app.save_prompt("triage_queue", &template).unwrap_err();
    assert!(err.contains("5,000"), "{err}");

    app.set_lanes(Some(work), None).unwrap();
    app.save_prompt("triage_queue", &template).unwrap();
}
