mod support;

use support::{Harness, alive, wait_for};

#[test]
fn settings_survive_a_restart() {
    let h = Harness::new();
    let app = h.app();
    assert_eq!(app.setting("last_project").unwrap(), None);
    app.set_setting("last_project", "work").unwrap();
    drop(app);

    assert_eq!(h.app().setting("last_project").unwrap().as_deref(), Some("work"));
}

#[test]
fn a_migrating_launch_keeps_a_backup_until_the_next_launch() {
    let h = Harness::new();
    let db = h.data_dir().join("lgtm.db");
    let bak = h.data_dir().join("lgtm.db.bak");
    // A database from before the first migration.
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("CREATE TABLE old (x); INSERT INTO old VALUES (42);")
        .unwrap();
    let old = std::fs::read(&db).unwrap();

    drop(h.app());
    assert_eq!(std::fs::read(&bak).unwrap(), old, "backup is the pre-migration file");

    drop(h.app());
    assert!(!bak.exists(), "the next successful launch removes the backup");
}

#[test]
fn doctor_runs_gh_and_claude_from_the_given_path() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\nhttps://example.test\n");
    h.claude_version("2.1.0 (fake)");

    let checks = h.app().doctor();

    let detail = |name: &str| {
        let c = checks.iter().find(|c| c.name == name).unwrap();
        assert!(c.ok, "{name} check failed: {}", c.detail);
        c.detail.clone()
    };
    assert_eq!(detail("gh"), "gh version 2.81.0 (fake)");
    assert_eq!(detail("claude"), "2.1.0 (fake)");
    assert_eq!(h.calls("gh")[0], "--version");
    assert_eq!(h.calls("claude")[0], "--version");
}

#[test]
fn doctor_names_a_missing_or_failing_tool_and_logs_its_stderr() {
    let h = Harness::new();
    h.uninstall_fake("claude");
    // No `--version` fixture, so fake gh exits 1 with an error on stderr.

    let checks = h.app().doctor();

    let gh = checks.iter().find(|c| c.name == "gh").unwrap();
    assert!(!gh.ok);
    assert!(gh.detail.contains("no fixture matches"), "{}", gh.detail);
    let claude = checks.iter().find(|c| c.name == "claude").unwrap();
    assert!(!claude.ok);
    assert_eq!(claude.detail, "claude not found on PATH");

    let log = std::fs::read_to_string(h.log_dir().join("2026-10-18.log")).unwrap();
    assert!(log.contains("fake gh: no fixture matches: --version"), "{log}");
}

#[test]
fn logs_older_than_seven_days_are_deleted_at_startup() {
    let h = Harness::new();
    for day in ["2026-10-11", "2026-10-12"] {
        std::fs::write(h.log_dir().join(format!("{day}.log")), "x\n").unwrap();
    }

    drop(h.app());

    assert!(!h.log_dir().join("2026-10-11.log").exists());
    assert!(h.log_dir().join("2026-10-12.log").exists());
    assert!(h.log_dir().join("2026-10-18.log").exists());
}

#[test]
fn shutdown_kills_each_child_with_everything_it_started() {
    let h = Harness::new();
    h.gh_fixture("version", "--version", "gh version 2.81.0 (fake)\n");
    let pid_file = h.path("grandchild.pid");
    // Fake claude starts a long-lived grandchild and waits on it.
    h.claude_grandchild("", true);
    let app = std::sync::Arc::new(h.app());

    let doctor = std::thread::spawn({
        let app = app.clone();
        move || app.doctor()
    });
    let pid = wait_for(|| std::fs::read_to_string(&pid_file).ok()?.trim().parse::<u32>().ok());
    app.shutdown();

    let checks = doctor.join().unwrap();
    assert!(!checks.iter().find(|c| c.name == "claude").unwrap().ok);
    wait_for(|| (!alive(pid)).then_some(()));
}

#[test]
fn fake_gh_records_writes_and_fake_claude_replays_its_transcript() {
    // Checks the harness itself, so later tickets can trust it.
    let h = Harness::new();
    h.gh_fixture("pr", "query PullRequest", "{\"data\":{}}\n");
    h.claude_transcript("{\"type\":\"system\"}\n{\"type\":\"result\"}\n");
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(h.path("bin").join(cmd)).args(args).output().unwrap()
    };

    let read = run("gh", &["api", "graphql", "-f", "query=query PullRequest { x }"]);
    assert_eq!(String::from_utf8_lossy(&read.stdout), "{\"data\":{}}\n");
    run("gh", &["api", "-X", "POST", "repos/o/r/pulls/1/reviews"]);
    assert_eq!(h.gh_writes(), ["api -X POST repos/o/r/pulls/1/reviews"]);

    let out = run("claude", &["-p", "--output-format", "stream-json"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "{\"type\":\"system\"}\n{\"type\":\"result\"}\n");
    assert_eq!(h.calls("claude"), ["-p --output-format stream-json"]);
}

#[test]
fn a_fresh_install_has_no_backup() {
    let h = Harness::new();
    drop(h.app());
    assert!(h.data_dir().join("lgtm.db").exists());
    assert!(!h.data_dir().join("lgtm.db.bak").exists());
}
