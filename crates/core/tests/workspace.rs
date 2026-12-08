//! The unreviewed-PR workspace beyond the diff itself: viewed marks and Open in editor.
mod support;

use std::{fs, path::Path, process::Command};

use lgtm_core::App;
use serde_json::json;
use support::{Harness, alive, kill, wait_for};

const HEAD: &str = "1111111111111111111111111111111111111111";
const NEW_HEAD: &str = "2222222222222222222222222222222222222222";

/// alice's Work Project holds acme/web, and her Inbox holds its PR #7 (`PR_7`).
fn setup(h: &Harness) -> App {
    h.gh_accounts(&[("alice", true)]);
    h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
    let node = json!({
        "id": "PR_7", "number": 7, "title": "PR 7", "url": "https://github.com/acme/web/pull/7",
        "isDraft": false, "updatedAt": "2026-10-18T08:00:00Z", "viewerDidAuthor": false,
        "repository": { "nameWithOwner": "acme/web" }, "author": { "login": "carol" },
        "headRefOid": "abc", "baseRefName": "main", "headRefName": "b7", "isCrossRepository": false,
        "additions": 1, "deletions": 0, "changedFiles": 1, "mergeable": "MERGEABLE", "reviewDecision": null,
        "statusCheckRollup": null, "reviewRequests": { "nodes": [] }, "viewerLatestReview": null,
        "closingIssuesReferences": { "nodes": [] }, "stack": null, "stackEntry": null,
        "baseRef": { "associatedPullRequests": { "nodes": [] } }
    });
    let page = json!({ "data": { "search": {
        "issueCount": 1, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [node]
    } } });
    h.gh_fixture("search", "api graphql", &page.to_string());
    let app = h.app();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.poll_inbox().unwrap();
    app
}

#[test]
fn viewed_marks_are_kept_per_file_for_the_head_they_were_made_on() {
    let h = Harness::new();
    let app = setup(&h);
    assert!(app.viewed_files("PR_7", HEAD).unwrap().is_empty());

    app.set_viewed("PR_7", HEAD, "src/app.rs", true).unwrap();
    app.set_viewed("PR_7", HEAD, "README.md", true).unwrap();
    app.set_viewed("PR_7", HEAD, "README.md", false).unwrap();
    drop(app);
    let app = h.app();

    assert_eq!(app.viewed_files("PR_7", HEAD).unwrap(), ["src/app.rs"], "kept across a restart");
    assert!(app.viewed_files("PR_7", NEW_HEAD).unwrap().is_empty(), "a new head starts unviewed");
    app.set_viewed("PR_7", NEW_HEAD, "README.md", true).unwrap();
    assert_eq!(app.viewed_files("PR_7", NEW_HEAD).unwrap(), ["README.md"]);
    assert!(app.viewed_files("PR_7", HEAD).unwrap().is_empty(), "marks on the old head are dropped");

    assert!(app.set_viewed("PR_unknown", HEAD, "a", true).is_err(), "only cached PRs");
    assert!(app.set_viewed("PR_7", "HEAD", "a", true).is_err(), "only full commit ids");
}

/// Waits for the detached editor to record `n` calls.
fn editor_calls(h: &Harness, n: usize) -> Vec<String> {
    for _ in 0..250 {
        if h.calls("editor").len() >= n {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.calls("editor")
}

#[test]
fn open_in_editor_runs_the_configured_command_at_file_and_line_in_the_linked_clone() {
    let h = Harness::new();
    h.install_fake("editor");
    let app = setup(&h);
    assert_eq!(app.editor_command().unwrap(), None);
    assert!(app.set_editor_command("  ").is_err());
    assert!(app.set_editor_command("editor -g").is_err(), "needs {{file}}");
    app.set_editor_command(" editor -g {file}:{line} ").unwrap();
    assert_eq!(app.editor_command().unwrap().as_deref(), Some("editor -g {file}:{line}"));

    let err = app.open_in_editor("PR_7", "src/app.rs", 12).unwrap_err();
    assert!(err.contains("linked clone"), "{err}");

    let clone = h.path("Projects").join("web");
    fs::create_dir_all(&clone).unwrap();
    git(&clone, &["init", "-q"]);
    git(&clone, &["remote", "add", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &clone).unwrap();

    app.open_in_editor("PR_7", "src/app.rs", 12).unwrap();
    // The editor is detached: wait for its log line so the next spawn can't overtake it.
    editor_calls(&h, 1);
    // A path with spaces or shell characters stays one argument: no shell runs the command.
    app.open_in_editor("PR_7", "docs/a b;$(x).md", 1).unwrap();

    // The file is the clone joined with the diff's path, as written (`/` even on Windows).
    let (c, at) = (clone.display(), |f: &str| clone.join(f).display().to_string());
    assert_eq!(
        editor_calls(&h, 2),
        [format!("2 -g {}:12 | {c}", at("src/app.rs")), format!("2 -g {}:1 | {c}", at("docs/a b;$(x).md"))]
    );
    for outside in ["../x", "/etc/passwd", "a/../../x", ""] {
        assert!(app.open_in_editor("PR_7", outside, 1).is_err(), "{outside} stays in the clone");
    }
    assert!(app.open_in_editor("PR_unknown", "a", 1).is_err());
    assert_eq!(h.calls("editor").len(), 2);
}

#[test]
fn an_editor_left_open_outlives_the_app() {
    let h = Harness::new();
    let app = setup(&h);
    let clone = h.path("Projects").join("web");
    fs::create_dir_all(&clone).unwrap();
    git(&clone, &["init", "-q"]);
    git(&clone, &["remote", "add", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &clone).unwrap();
    let pid_file = h.path("editor.pid");
    h.install_fake("stay-open");
    app.set_editor_command("stay-open {file}").unwrap();

    app.open_in_editor("PR_7", "a.rs", 1).unwrap();
    let pid = wait_for(|| fs::read_to_string(&pid_file).ok()?.trim().parse::<u32>().ok());
    app.shutdown();
    std::thread::sleep(std::time::Duration::from_millis(200));

    let survived = alive(pid);
    kill(pid);
    assert!(survived);
}

#[test]
fn open_in_editor_without_a_command_points_to_settings() {
    let h = Harness::new();
    let app = setup(&h);
    let err = app.open_in_editor("PR_7", "a", 1).unwrap_err();
    assert!(err.contains("Settings"), "{err}");
}

#[test]
fn open_in_editor_takes_a_quoted_program_path_with_spaces() {
    let h = Harness::new();
    let app = setup(&h);
    // The fake records into the harness root: two levels above its own path.
    let tools = h.path("My Tools");
    fs::create_dir_all(&tools).unwrap();
    let editor = support::install_fake(&tools, "editor");
    let clone = h.path("Projects").join("web");
    fs::create_dir_all(&clone).unwrap();
    git(&clone, &["init", "-q"]);
    git(&clone, &["remote", "add", "origin", "https://github.com/acme/web.git"]);
    app.link_clone("acme/web", &clone).unwrap();

    assert!(app.set_editor_command("\"editor {file}").is_err(), "an unclosed quote is refused");
    app.set_editor_command(&format!("\"{}\" -g \"{{file}}:{{line}}\"", editor.display())).unwrap();
    app.open_in_editor("PR_7", "src/app.rs", 3).unwrap();

    let file = clone.join("src/app.rs");
    assert_eq!(editor_calls(&h, 1), [format!("2 -g {}:3 | {}", file.display(), clone.display())]);
}

/// Runs the real git for test setup (never through the app's PATH).
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").args(["-c", "init.defaultBranch=main"]).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}
