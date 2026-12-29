mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use lgtm_core::CloneProposal;
use serde_json::json;
use support::{
    Harness,
    remote::{Remote, pr_node},
};

fn setup() -> (Harness, i64) {
    let h = Harness::new();
    h.install_fake("git");
    h.gh_accounts(&[("alice", true)]);
    for repo in ["acme/web", "acme/api"] {
        h.gh_fixture(&format!("reach-{}", repo.replace('/', "-")), &format!("api repos/{repo} "), &format!("{repo}\n"));
    }
    let app = h.app();
    app.set_repos_folders(&[h.home().join("Projects")]).unwrap();
    let work = app.create_project("Work", "alice").unwrap();
    app.add_repo(work, "acme/web").unwrap();
    app.add_repo(work, "acme/api").unwrap();
    (h, work)
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn clone_at(dir: &Path, url: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    git(dir, &["remote", "add", "origin", url]);
    dir.to_path_buf()
}

fn proposal(repo: &str, path: &Path) -> CloneProposal {
    CloneProposal { repo: repo.into(), path: path.to_path_buf(), tracked: true }
}

fn new_proposal(repo: &str, path: &Path) -> CloneProposal {
    CloneProposal { tracked: false, ..proposal(repo, path) }
}

fn assert_hooks_off(h: &Harness) {
    let calls = h.calls("git");
    assert!(!calls.is_empty());
    let prefix = h.git_prefix();
    for call in calls {
        assert!(call.starts_with(&prefix), "{call}");
    }
}

#[test]
fn clones_under_the_repos_folders_are_proposed_by_origin_and_linked_once_confirmed() {
    let (h, _) = setup();
    let projects = h.home().join("Projects");
    let web = clone_at(&projects.join("web"), "git@github.com:acme/web.git");
    let api = clone_at(&projects.join("work/clients/api"), "https://github.com/ACME/api");
    clone_at(&projects.join("a/b/c/too-deep"), "https://github.com/acme/web.git");
    let fork = clone_at(&projects.join("fork"), "https://github.com/someone/else.git");
    clone_at(&projects.join("elsewhere"), "https://gitlab.com/acme/web.git");
    fs::create_dir_all(projects.join("notes")).unwrap();
    let app = h.app();

    assert_eq!(
        app.clone_proposals().unwrap(),
        [proposal("acme/api", &api), proposal("acme/web", &web), new_proposal("someone/else", &fork)]
    );
    assert!(app.repos().unwrap().iter().all(|r| r.clone.is_none()), "nothing links without a confirm");

    assert!(app.link_clone("acme/api", &web).is_err(), "origin must match the repo");
    app.link_clone("acme/web", &web).unwrap();
    let repos = h.app().repos().unwrap();
    assert_eq!(repos.iter().find(|r| r.name == "acme/web").unwrap().clone, Some(web));
    assert_eq!(app.clone_proposals().unwrap(), [proposal("acme/api", &api), new_proposal("someone/else", &fork)]);

    app.link_clone("someone/else", &fork).unwrap();
    let repos = h.app().repos().unwrap();
    let added = repos.iter().find(|r| r.name == "someone/else").unwrap();
    assert_eq!((added.project, added.clone.clone()), (None, Some(fork)));
    assert_hooks_off(&h);
}

#[test]
fn a_repo_is_added_from_a_folder_and_untracking_keeps_it_out_until_added_again() {
    let (h, _) = setup();
    let lib = clone_at(&h.home().join("Projects/lib"), "git@github.com:acme/lib.git");
    let app = h.app();

    assert!(app.add_local_repo(Path::new("relative")).is_err());
    assert!(app.add_local_repo(&h.path("nowhere")).is_err());
    assert_eq!(app.add_local_repo(&lib).unwrap(), "acme/lib");
    let found = app.repos().unwrap().into_iter().find(|r| r.name == "acme/lib").unwrap();
    assert_eq!((found.project, found.clone), (None, Some(lib.clone())));

    app.untrack_repo("acme/lib").unwrap();
    assert!(app.repos().unwrap().iter().all(|r| r.name != "acme/lib"));
    assert!(app.clone_proposals().unwrap().iter().all(|p| p.repo != "acme/lib"), "not proposed while untracked");

    assert_eq!(app.add_local_repo(&lib).unwrap(), "acme/lib");
    assert!(app.repos().unwrap().iter().any(|r| r.name == "acme/lib"));
}

#[test]
fn the_folder_scan_is_reused_until_the_repos_folders_are_saved_or_ten_minutes_pass() {
    let (h, _) = setup();
    let projects = h.home().join("Projects");
    let web = clone_at(&projects.join("web"), "https://github.com/acme/web.git");
    let app = h.app();
    assert_eq!(app.clone_proposals().unwrap(), [proposal("acme/web", &web)]);

    let api = clone_at(&projects.join("api"), "https://github.com/acme/api.git");
    assert_eq!(app.clone_proposals().unwrap(), [proposal("acme/web", &web)], "each Inbox poll reuses the last scan");
    *h.now.lock().unwrap() += chrono::Duration::minutes(10);
    assert_eq!(app.clone_proposals().unwrap(), [proposal("acme/api", &api), proposal("acme/web", &web)]);

    let other = clone_at(&projects.join("other"), "https://github.com/acme/other.git");
    app.set_repos_folders(&[projects]).unwrap();
    assert!(app.clone_proposals().unwrap().contains(&new_proposal("acme/other", &other)), "saving the Repos folders rescans");
}

#[test]
fn repos_folders_are_configurable() {
    let (h, _) = setup();
    clone_at(&h.home().join("Projects/web"), "https://github.com/acme/web.git");
    let api = clone_at(&h.path("src/api"), "https://github.com/acme/api.git");
    let app = h.app();

    app.set_repos_folders(&[h.path("src")]).unwrap();

    assert_eq!(h.app().repos_folders().unwrap(), [h.path("src")]);
    assert_eq!(app.clone_proposals().unwrap(), [proposal("acme/api", &api)]);
    assert!(app.set_repos_folders(&["relative".into()]).is_err());
}

fn remotes(h: &Harness, repos: &[&str]) {
    for repo in repos {
        let work = h.path(&format!("work/{repo}"));
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "-q"]);
        fs::write(work.join("README.md"), "hi\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-qm", "first"]);
        let bare = h.path(&format!("remotes/{repo}.git"));
        git(h.root.path(), &["clone", "-q", "--bare", work.to_str().unwrap(), bare.to_str().unwrap()]);
        // Serving partial clones from a file:// remote needs the server side to allow filters.
        git(&bare, &["config", "uploadpack.allowFilter", "true"]);
    }
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn a_repo_with_no_linked_clone_gets_a_blobless_cache_clone() {
    let (h, _) = setup();
    remotes(&h, &["acme/web", "acme/api"]);
    let web = clone_at(&h.home().join("Projects/web"), "https://github.com/acme/web.git");
    let app = h.app();
    app.link_clone("acme/web", &web).unwrap();

    let cache = h.cache_dir().join("clones/acme/api");
    assert_eq!(app.repo_source("acme/api", "alice").unwrap(), cache);
    assert_eq!(git_out(&cache, &["config", "remote.origin.partialclonefilter"]), "blob:none");
    assert_eq!(git_out(&cache, &["log", "--format=%s", "HEAD"]), "first");
    // Asking again reuses it; a linked repo uses the user's clone and gets no cache clone.
    assert_eq!(app.repo_source("acme/api", "alice").unwrap(), cache);
    assert_eq!(app.repo_source("acme/web", "alice").unwrap(), web);
    assert!(!h.cache_dir().join("clones/acme/web").exists());
    assert_eq!(h.calls("git").iter().filter(|c| c.contains(" clone ")).count(), 1);
    assert!(app.repo_source("acme/nope", "alice").is_err());
    assert_hooks_off(&h);
    assert!(h.gh_writes().is_empty());
}

#[test]
fn clear_cache_removes_every_cache_clone_and_the_next_use_clones_again() {
    let (h, _) = setup();
    remotes(&h, &["acme/web"]);
    let app = h.app();
    let cached = |app: &lgtm_core::App| app.repos().unwrap().into_iter().filter(|r| r.cached).map(|r| r.name).collect::<Vec<_>>();
    assert!(cached(&app).is_empty(), "nothing cloned yet");
    let cache = app.repo_source("acme/web", "alice").unwrap();
    assert_eq!(cached(&app), ["acme/web"]);

    app.clear_cache().unwrap();
    assert!(!h.cache_dir().join("clones").exists());
    assert!(cached(&app).is_empty());
    app.clear_cache().unwrap();

    assert_eq!(app.repo_source("acme/web", "alice").unwrap(), cache);
    assert!(cache.exists());
}

#[test]
fn a_cache_clone_uses_the_projects_account_or_without_a_project_the_one_that_found_the_pr() {
    for (project, token) in [(None, "gho_bob"), (Some("alice"), "gho_alice")] {
        let h = Harness::new();
        h.install_fake("git");
        h.gh_accounts(&[("alice", true), ("bob", false)]);
        let r = Remote::new(&h);
        r.commit(&[("README.md", Some("hi\n"))]);
        r.branch_from("feature", "main");
        r.commit(&[("README.md", Some("hello\n"))]);
        r.push_pr(7, "feature");
        for (login, nodes) in [("alice", vec![]), ("bob", vec![pr_node(7, "main", "feature")])] {
            let page = json!({ "data": { "search": {
                "issueCount": nodes.len(), "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes
            } } });
            h.gh_fixture(&format!("search-{login}"), &format!("GH_TOKEN=gho_{login} api graphql"), &page.to_string());
        }
        h.gh_fixture("reach", "api repos/acme/web ", "acme/web\n");
        let app = h.app();
        app.poll_inbox().unwrap();
        if let Some(account) = project {
            let work = app.create_project("Work", account).unwrap();
            app.add_repo(work, "acme/web").unwrap();
        }

        app.pr_diff("PR_7").unwrap();

        let tokens = fs::read_to_string(h.path("git.tokens")).unwrap();
        let clones: Vec<_> =
            h.calls("git").into_iter().zip(tokens.lines()).filter(|(c, _)| c.contains(" clone ")).map(|(_, t)| t.to_owned()).collect();
        assert_eq!(clones, [token], "project account: {project:?}");
    }
}
