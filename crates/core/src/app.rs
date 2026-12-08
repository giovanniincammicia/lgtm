use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Condvar, Mutex, mpsc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;

use crate::{
    agent::{self, Agent, AgentSpec, Event, Model},
    chat::{self, Message, Proposal, Thread},
    diff::{self, PrDiff},
    doctor::Check,
    findings::{self, FindingEdit, NewFinding},
    github::{self, Account, FailingCheck, IssuePeek},
    issue_drafts::{self, IssueDraft},
    inbox::{self, ClosingIssue, Inbox, InboxProject, Pr, StackLine, Status},
    launch,
    log::Log,
    posting::{self, CommentDraft, DraftEdit, PostDraft},
    prompts::{self, Prompt},
    repos,
    diagrams,
    review::{self, IssueBadge, Review, RunInfo, Tour},
    runs::{self, Inputs, Outcome, Started},
    spawn::Spawner,
    store::Store,
    triage::{self, IssuesView, TriageRepo},
};

/// How a triage session was opened, and the command that opens it by hand.
#[derive(Debug, Clone, Serialize)]
pub struct Launch {
    /// "desktop", "terminal", or "copy" (nothing opened: the user runs `command`)
    pub via: &'static str,
    pub command: String,
}

/// A created Issue's badge, and Triage opened on it (or why it could not open); None when the
/// setting says to do nothing.
#[derive(Debug, Clone, Serialize)]
pub struct CreatedIssue {
    pub issue: IssueBadge,
    pub triage: Option<Result<Launch, String>>,
}

/// Injected so tests control time (log file dates, retention).
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct AppConfig {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    /// Cache clones and PR worktrees go under here.
    pub cache_dir: PathBuf,
    /// Edited prompts go under here.
    pub config_dir: PathBuf,
    /// The user's home: where Claude Code keeps its plugins.
    pub home: PathBuf,
    /// The PATH every child process gets (the login-shell PATH in the real app).
    pub path: OsString,
    /// Where `path` came from, for the log.
    pub path_source: String,
    /// The login shell and why its PATH could not be read, when `path` is the inherited one
    /// because of that.
    pub login_shell_failure: Option<(String, String)>,
    pub clock: Clock,
    /// Whether ANTHROPIC_API_KEY is set in the environment children inherit. The Doctor
    /// reports it as information; the app never strips it.
    pub anthropic_api_key: bool,
    /// Where cache clones come from, as `<this>owner/name.git`: `https://github.com/` in
    /// the real app.
    pub github_git: String,
    /// The command (program, then args) the agent runs as its stdio MCP server; the app
    /// appends the Run's socket path. The app binary with `--mcp-relay` in the real app.
    pub mcp_relay: Vec<String>,
}

/// The model and effort a Review runs with by default.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelChoice {
    /// A `Model::value`.
    pub model: String,
    pub effort: Option<String>,
    /// Set when the saved model is no longer offered and `default` stands in.
    pub warning: Option<String>,
}

/// A named group of repos read, posted and triaged by exactly one account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub account: String,
    /// False when `gh` is no longer logged in to `account`; the Project then shows
    /// "account unavailable" and nothing falls back to another account.
    pub account_available: bool,
}

/// A repo the app knows of. `project` None means it shows under "No Project".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Repo {
    pub id: i64,
    /// owner/name
    pub name: String,
    pub project: Option<i64>,
    pub auto_review: bool,
    /// RFC 3339, UTC.
    pub first_seen: String,
    /// The user's own clone, once a proposed link is confirmed. None: the cache clone.
    pub clone: Option<PathBuf>,
    /// A cache clone exists for it (made on first review when there's no linked clone).
    pub cached: bool,
}

/// A local clone found under the Repos folders that isn't linked yet: of a tracked repo without a
/// linked clone, or (`tracked` false) of a repo not tracked yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CloneProposal {
    /// owner/name
    pub repo: String,
    pub path: PathBuf,
    pub tracked: bool,
}

/// A newly found repo waiting on Repo setup: tracked through an Inbox PR, or (`tracked` false)
/// a clone of a repo not tracked yet. `clone` is a local clone found for it, not linked yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PendingRepo {
    /// owner/name
    pub repo: String,
    pub clone: Option<PathBuf>,
    pub tracked: bool,
}

/// What turning auto-review on costs on the current login. `guard_link` when the sentence
/// names the subscription guard, so the UI links to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AutoReviewCost {
    pub text: String,
    pub guard_link: bool,
}

/// One picker line: a repo the Project's account can reach, and the Project it is in now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PickerRepo {
    pub name: String,
    pub project: Option<i64>,
}

/// The core service: everything the UI can do goes through here. Tauri commands are thin
/// wrappers over these methods, and tests drive the same methods.
pub struct App {
    /// Shared with each Thread's ChatServer, which outlives any one call.
    store: Arc<Mutex<Store>>,
    spawner: Arc<Spawner>,
    log: Arc<Log>,
    clock: Clock,
    data_dir: PathBuf,
    /// The CLI's model list, read once per launch.
    models: Mutex<Option<Vec<Model>>>,
    cache_dir: PathBuf,
    config_dir: PathBuf,
    home: PathBuf,
    anthropic_api_key: bool,
    login_shell_failure: Option<(String, String)>,
    github_git: String,
    mcp_relay: Vec<String>,
    /// Held while a cache clone is made or cleared, so two never race on one folder.
    cache: Mutex<()>,
    /// Held while a PR worktree is fetched and checked out.
    worktrees: Mutex<()>,
    /// Held while a Run runs: one at a time.
    queue: Mutex<()>,
    /// The running Run, its PR and its halt flag (see `runs::STOP`).
    active: Mutex<Option<(i64, String, Arc<AtomicU8>)>>,
    /// Set when the queue may have new work (or the app quits); wakes `work_queue`.
    wake: (Mutex<bool>, Condvar),
    quitting: AtomicBool,
    /// Held while a review is being posted: one click, one post.
    posting: Mutex<()>,
    /// Threads with a turn in progress: their PR and Stop flag. A Run's worktree checkout
    /// waits on the condvar until no turn on its PR is in here.
    chat_turns: (Mutex<HashMap<i64, Turn>>, Condvar),
    /// The live session of each Thread whose agent is up, between turns.
    sessions: Mutex<HashMap<i64, Session>>,
    /// The last Repos folder scan and when it ran: every Inbox poll asks, so it is reused for
    /// `RESCAN` and dropped when the Repos folders are saved.
    clones: Mutex<Option<(DateTime<Utc>, Clones)>>,
}

/// Clones found under the Repos folders, as (owner/name, path).
type Clones = Vec<(String, PathBuf)>;

/// How long a Repos folder scan is reused.
const RESCAN: chrono::Duration = chrono::Duration::minutes(10);

/// A chat turn in progress: its PR's node id and its Stop flag.
type Turn = (String, Arc<AtomicBool>);

/// A Thread's `claude` process and the ChatServer it calls.
struct Session {
    /// The PR's node id.
    pr: String,
    agent: Agent,
    _server: chat::Server,
    /// Relaunched with `--resume`: if it fails before answering, the Thread is restored.
    resumed: bool,
    /// When its last turn ended, by the app's clock.
    idle_since: DateTime<Utc>,
}

/// How long a Thread's session may sit idle before its process is ended.
const CHAT_IDLE: chrono::TimeDelta = chrono::TimeDelta::minutes(10);

/// Said in a Thread whose kept session could not be resumed.
const RESTORED: &str = "Conversation restored.";

impl App {
    pub fn new(config: AppConfig) -> Result<App, String> {
        let log = Arc::new(Log::open(config.log_dir, config.clock.clone())?);
        let store = Store::open(&config.data_dir).inspect_err(|e| log.write(&format!("store: {e}")))?;
        log.write("started");
        log.write(&format!("PATH {}: {}", config.path_source, config.path.to_string_lossy()));
        let now = (config.clock)().to_rfc3339_opts(SecondsFormat::Secs, true);
        let recovered = runs::recover(store.conn(), &now)?;
        if recovered > 0 {
            log.write(&format!("{recovered} run(s) left running by the last session marked interrupted"));
        }
        repos::clear_stale_locks(&config.cache_dir.join("worktrees"));
        let git_hooks = config.data_dir.join("git-hooks");
        std::fs::create_dir_all(&git_hooks).map_err(|e| format!("create {}: {e}", git_hooks.display()))?;
        Ok(App {
            store: Arc::new(Mutex::new(store)),
            spawner: Arc::new(Spawner::new(config.path, log.clone(), git_hooks)),
            log,
            clock: config.clock,
            data_dir: config.data_dir,
            models: Mutex::default(),
            cache_dir: config.cache_dir,
            config_dir: config.config_dir,
            home: config.home,
            anthropic_api_key: config.anthropic_api_key,
            login_shell_failure: config.login_shell_failure,
            github_git: config.github_git,
            mcp_relay: config.mcp_relay,
            cache: Mutex::default(),
            worktrees: Mutex::default(),
            queue: Mutex::default(),
            active: Mutex::default(),
            wake: Default::default(),
            quitting: AtomicBool::new(false),
            posting: Mutex::default(),
            chat_turns: Default::default(),
            sessions: Mutex::default(),
            clones: Mutex::default(),
        })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        self.store.lock().unwrap().setting(key)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.store.lock().unwrap().set_setting(key, value)
    }

    /// The github.com accounts `gh` is logged in to, read fresh on every call.
    pub fn accounts(&self) -> Result<Vec<Account>, String> {
        github::accounts(&self.spawner)
    }

    pub fn projects(&self) -> Result<Vec<Project>, String> {
        let accounts = self.accounts()?;
        let rows = self.store.lock().unwrap().projects()?;
        Ok(rows
            .into_iter()
            .map(|(id, name, account)| {
                let account_available = accounts.iter().any(|a| a.login == account);
                Project { id, name, account, account_available }
            })
            .collect())
    }

    pub fn create_project(&self, name: &str, account: &str) -> Result<i64, String> {
        let name = project_name(name)?;
        self.logged_in(account)?;
        self.store.lock().unwrap().create_project(name, account)
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<(), String> {
        self.store.lock().unwrap().rename_project(id, project_name(name)?)
    }

    pub fn set_project_account(&self, id: i64, account: &str) -> Result<(), String> {
        self.logged_in(account)?;
        self.store.lock().unwrap().set_project_account(id, account)
    }

    pub fn delete_project(&self, id: i64) -> Result<(), String> {
        self.store.lock().unwrap().delete_project(id)
    }

    pub fn repos(&self) -> Result<Vec<Repo>, String> {
        let rows = self.store.lock().unwrap().repos()?;
        Ok(rows
            .into_iter()
            .map(|(id, name, project, auto_review, first_seen, clone)| Repo {
                id,
                project,
                auto_review,
                first_seen,
                clone: clone.map(PathBuf::from),
                cached: self.clones_dir().join(&name).is_dir(),
                name,
            })
            .collect())
    }

    /// Every repo the Project's account can reach, as GitHub lists them.
    pub fn repo_picker(&self, project: i64) -> Result<Vec<PickerRepo>, String> {
        let account = self.store.lock().unwrap().project_account(project)?;
        let out = github::gh_as(
            &self.spawner,
            &account,
            &["api", "--paginate", "user/repos?per_page=100", "--jq", ".[].full_name"],
        )?;
        let known = self.repos()?;
        Ok(out
            .lines()
            .filter(|l| !l.is_empty())
            .map(|name| PickerRepo {
                name: name.into(),
                project: known.iter().find(|r| r.name.eq_ignore_ascii_case(name)).and_then(|r| r.project),
            })
            .collect())
    }

    /// Adds a picked or typed `owner/repo` to a Project.
    /// Refused when the repo is already in another Project: that takes `move_repo`.
    pub fn add_repo(&self, project: i64, name: &str) -> Result<(), String> {
        if let Some(other) = self.repo(name)?.and_then(|r| r.project).filter(|&p| p != project) {
            let other = self.projects()?.into_iter().find(|p| p.id == other).map(|p| p.name).unwrap_or_default();
            return Err(format!("{} is already in {other}; move it from there", name.trim()));
        }
        let name = self.put_repo(project, name)?;
        self.store.lock().unwrap().set_up(&name)
    }

    /// Moves a repo into a Project (which must reach it) or, with None, to "No Project".
    /// Its Reviews follow the repo; nothing is deleted.
    pub fn move_repo(&self, name: &str, project: Option<i64>) -> Result<(), String> {
        match project {
            Some(project) => self.put_repo(project, name).map(drop),
            None => {
                let repo = self.repo(name)?.ok_or_else(|| format!("no repo {}", name.trim()))?;
                self.store.lock().unwrap().put_repo(&repo.name, None, &repo.first_seen)
            }
        }
    }

    /// The repo's auto-review switch (Settings → Projects, or Repo setup); off for new repos.
    pub fn set_repo_auto_review(&self, name: &str, on: bool) -> Result<(), String> {
        let changed = self
            .store
            .lock()
            .unwrap()
            .conn()
            .execute("UPDATE repos SET auto_review = ?2 WHERE name = ?1", rusqlite::params![name.trim(), on])
            .map_err(|e| e.to_string())?;
        match changed {
            0 => Err(format!("no repo {}", name.trim())),
            _ => Ok(()),
        }
    }

    fn repo(&self, name: &str) -> Result<Option<Repo>, String> {
        Ok(self.repos()?.into_iter().find(|r| r.name.eq_ignore_ascii_case(name.trim())))
    }

    /// Checks the Project's account can reach `name`, then puts the repo in that Project;
    /// returns its name as GitHub spells it.
    fn put_repo(&self, project: i64, name: &str) -> Result<String, String> {
        let name = repo_name(name)?;
        let account = self.store.lock().unwrap().project_account(project)?;
        let found = github::gh_as(&self.spawner, &account, &["api", &format!("repos/{name}"), "--jq", ".full_name"])
            .map_err(|e| format!("{account} can't reach {name}: {e}"))?;
        let now = (self.clock)().to_rfc3339_opts(SecondsFormat::Secs, true);
        self.store.lock().unwrap().put_repo(found.trim(), Some(project), &now)?;
        Ok(found.trim().to_owned())
    }

    fn logged_in(&self, account: &str) -> Result<(), String> {
        match self.accounts()?.iter().any(|a| a.login == account) {
            true => Ok(()),
            false => Err(format!("gh is not logged in to {account}: run `gh auth login`")),
        }
    }

    /// Polls every working account's Inbox search and returns the new Inbox. A PR seen by two
    /// accounts is kept once, from the first account. An account whose search fails keeps the
    /// PRs it had and is named in `poll_error`; when every search fails the poll fails and the
    /// cache is left as it was.
    pub fn poll_inbox(&self) -> Result<Inbox, String> {
        let mut seen = std::collections::HashSet::new();
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        let accounts = self.accounts()?;
        let working: Vec<_> = accounts.iter().filter(|a| a.ok).collect();
        for account in &working {
            let prs = match github::inbox_search(&self.spawner, &account.login) {
                Ok(prs) => prs,
                Err(e) => {
                    errors.push(e);
                    self.cached_inbox(&account.login)?
                }
            };
            for pr in prs {
                if seen.insert(pr.url.clone()) {
                    let data = serde_json::to_string(&pr).map_err(|e| e.to_string())?;
                    rows.push((pr.id, pr.account, pr.repository.name_with_owner, data));
                }
            }
        }
        let poll_error = (!errors.is_empty()).then(|| errors.join("; "));
        if let Some(e) = poll_error.clone().filter(|_| errors.len() == working.len()) {
            return Err(e);
        }
        let now = (self.clock)().to_rfc3339_opts(SecondsFormat::Secs, true);
        let first_poll = self.setting("inbox_polled_at")?.is_none();
        self.store.lock().unwrap().save_inbox(&rows, &now)?;
        if let Err(e) = self.auto_review(first_poll) {
            self.log.write(&format!("auto-review: {e}"));
        }
        if let Err(e) = self.delete_ended() {
            // The PRs stay; the next poll asks again.
            self.log.write(&format!("closed-PR lookup: {e}"));
        }
        Ok(Inbox { poll_error, ..self.inbox()? })
    }

    /// The PRs the last poll kept for `account`.
    fn cached_inbox(&self, account: &str) -> Result<Vec<Pr>, String> {
        let cached = self.store.lock().unwrap().inbox()?;
        let prs = cached.iter().map(|json| serde_json::from_str::<Pr>(json).map_err(|e| format!("cached PR: {e}")));
        Ok(prs.collect::<Result<Vec<_>, _>>()?.into_iter().filter(|pr| pr.account == account).collect())
    }

    /// Deletes everything held about each PR that left the Inbox because it merged or closed
    /// (or is gone from GitHub). One lookup per account.
    fn delete_ended(&self) -> Result<(), String> {
        let left = self.store.lock().unwrap().left_inbox()?;
        let mut accounts: Vec<&str> = left.iter().map(|r| r.1.as_str()).collect();
        accounts.sort();
        accounts.dedup();
        for account in accounts {
            let ids: Vec<String> = left.iter().filter(|r| r.1 == account).map(|r| r.0.clone()).collect();
            // shortcut: GitHub takes at most 100 ids per `nodes` query, so over 100 left PRs on
            // one account take several queries.
            for chunk in ids.chunks(100) {
                for id in github::ended_prs(&self.spawner, account, chunk)? {
                    let json = &left.iter().find(|r| r.0 == id).ok_or("lookup returned an unknown PR")?.2;
                    let pr: Pr = serde_json::from_str(json).map_err(|e| format!("cached PR: {e}"))?;
                    self.delete_pr(&pr)?;
                }
            }
        }
        Ok(())
    }

    /// Removes the PR's worktree and `refs/lgtm/<n>/` from its repo's source (never a
    /// branch, remote or other worktree of the user's clone), then its rows.
    fn delete_pr(&self, pr: &Pr) -> Result<(), String> {
        self.stop_pr_run(&pr.id);
        self.end_chat(&pr.id);
        let worktree = self.worktree_dir(pr);
        // Never makes a cache clone just to delete from it.
        let cache = self.clones_dir().join(&pr.repository.name_with_owner);
        let source = self.repo(&pr.repository.name_with_owner)?.and_then(|r| r.clone).filter(|c| c.is_dir());
        let source = source.or_else(|| cache.is_dir().then_some(cache));
        let _held = self.worktrees.lock().unwrap();
        if let Some(source) = &source {
            if worktree.exists() {
                let path = worktree.to_str().ok_or("worktree path is not valid UTF-8")?;
                // On failure (its metadata already gone) the folder is removed below.
                let _ = repos::git(&self.spawner, source, &["worktree", "remove", "--force", "--force", path], None);
            }
            let prefix = format!("refs/lgtm/{}/", pr.number);
            let refs = repos::git(&self.spawner, source, &["for-each-ref", "--format=%(refname)", &prefix], None)?;
            for r in refs.lines() {
                repos::git(&self.spawner, source, &["update-ref", "-d", r], None)?;
            }
        }
        match std::fs::remove_dir_all(&worktree) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("remove {}: {e}", worktree.display())),
            _ => {}
        }
        self.store.lock().unwrap().delete_pr(&pr.id)?;
        self.log.write(&format!("deleted PR {}: merged or closed", pr.id));
        Ok(())
    }

    /// The Inbox from the last poll's data, without calling GitHub.
    pub fn inbox(&self) -> Result<Inbox, String> {
        let paused = self.auto_review_paused()?;
        let store = self.store.lock().unwrap();
        let prs: Vec<Pr> = store
            .inbox()?
            .iter()
            .map(|json| {
                let mut pr: Pr = serde_json::from_str(json).map_err(|e| format!("cached PR: {e}"))?;
                pr.size = Some(inbox::Size::of(pr.additions + pr.deletions));
                pr.review = runs::row(store.conn(), &pr.id, Some(&pr), paused)?;
                Ok::<_, String>(pr)
            })
            .collect::<Result<_, _>>()?;
        let repos = store.repos()?;
        let project_of = |pr: &Pr| {
            let name = &pr.repository.name_with_owner;
            repos.iter().find(|r| r.1.eq_ignore_ascii_case(name)).and_then(|r| r.2)
        };
        let entries = store.projects()?.into_iter().map(|(id, name, _)| (Some(id), name));
        let projects: Vec<InboxProject> = entries
            .chain([(None, "No Project".to_owned())])
            .map(|(id, name)| {
                let groups = inbox::group(prs.iter().filter(|pr| project_of(pr) == id).cloned().collect());
                // Counted per PR: a Stack in Needs my review may carry members that don't.
                let needs_review =
                    groups.iter().flat_map(|g| &g.prs).filter(|p| Status::of(p) == Status::NeedsMyReview).count();
                InboxProject { id, name, needs_review, groups }
            })
            .collect();
        // Unset: nothing selected yet. "none": "No Project".
        let last: Option<Option<i64>> = store.setting("inbox_project")?.map(|v| v.parse().ok());
        // "No Project" is always there, so there is always an entry to fall back to.
        let selected = projects.iter().find(|p| Some(p.id) == last).unwrap_or(&projects[0]).id;
        Ok(Inbox {
            polled_at: store.setting("inbox_polled_at")?,
            selected,
            poll_minutes: store.setting("inbox_poll_minutes")?.and_then(|v| v.parse().ok()).unwrap_or(2),
            projects,
            poll_error: None,
        })
    }

    /// The failing checks on an Inbox PR's head, asked as the account that reached it.
    pub fn failing_checks(&self, pr: &str) -> Result<Vec<FailingCheck>, String> {
        let pr = self.cached_pr(pr)?;
        github::failing_checks(&self.spawner, &pr.account, &pr.id)
    }

    /// The Issues an Inbox PR is meant to close: GitHub's closing references, plus, when the PR
    /// targets another branch than the default (where GitHub doesn't link them), the Issues its
    /// body closes by keyword.
    pub fn linked_issues(&self, id: &str) -> Result<Vec<ClosingIssue>, String> {
        let pr = self.cached_pr(id)?;
        let mut issues = pr.closing_issues_references.nodes.clone();
        let default = pr.repository.default_branch_ref.as_ref().map(|b| b.name.as_str());
        // shortcut: data polled before the default branch was asked skips the scan until the next poll.
        if default.is_none_or(|d| d == pr.base_ref_name) {
            return Ok(issues);
        }
        let body = github::pr_body(&self.spawner, &pr.account, &pr.id)?;
        let known = |r: &(String, u64)| {
            issues.iter().any(|i| i.number == r.1 && i.repository.name_with_owner.eq_ignore_ascii_case(&r.0))
        };
        let refs: Vec<_> = inbox::closing_refs(&body, &pr.repository.name_with_owner).into_iter().filter(|r| !known(r)).collect();
        if !refs.is_empty() {
            issues.extend(github::issues(&self.spawner, &pr.account, &refs)?);
        }
        Ok(issues)
    }

    /// Inbox PR `id`'s parent and children in its Stack, from the last poll's data.
    pub fn pr_stack(&self, id: &str) -> Result<StackLine, String> {
        let prs = self.store.lock().unwrap().inbox()?;
        let prs: Vec<Pr> = prs.iter().map(|j| serde_json::from_str(j).map_err(|e| format!("cached PR: {e}"))).collect::<Result<_, _>>()?;
        inbox::stack_line(&prs, id).ok_or_else(|| format!("PR {id} is not in the Inbox"))
    }

    /// Issue `repo`#`number` linked from Inbox PR `id`, with its first body lines, asked as the
    /// account that reached the PR. Fetched when the peek opens, never with the chips.
    pub fn issue_peek(&self, id: &str, repo: &str, number: u64) -> Result<IssuePeek, String> {
        let pr = self.cached_pr(id)?;
        github::issue_peek(&self.spawner, &pr.account, repo, number)
    }

    /// Project `project`'s Issues view: every open Issue in its repos placed in its Lanes,
    /// asked as its account.
    pub fn issues(&self, project: i64) -> Result<IssuesView, String> {
        let account = self.store.lock().unwrap().project_account(project)?;
        let lanes = self.board_lanes(Some(project))?;
        let repos: Vec<Repo> = self.repos()?.into_iter().filter(|r| r.project == Some(project)).collect();
        let names: Vec<String> = repos.iter().map(|r| r.name.clone()).collect();
        let found = if names.is_empty() { vec![] } else { github::issue_search(&self.spawner, &account, &names)? };
        let repos = repos.into_iter().map(|r| TriageRepo { name: r.name, clone: r.clone }).collect();
        Ok(IssuesView { repos, lanes: triage::group(found, &lanes) })
    }

    /// The labelled Lanes: with None, the global list (defaults when unset); with a Project, its
    /// override, None when it uses the global list.
    pub fn lanes(&self, project: Option<i64>) -> Result<Option<Vec<String>>, String> {
        let json = match project {
            Some(id) => self.store.lock().unwrap().project_lanes(id)?,
            None => match self.setting("lanes")? {
                Some(j) => Some(j),
                None => return Ok(Some(triage::default_lanes())),
            },
        };
        json.map(|j| serde_json::from_str(&j).map_err(|e| format!("stored Lanes: {e}"))).transpose()
    }

    /// Sets the global Lanes (None: back to the defaults) or a Project's override (None: drop it).
    pub fn set_lanes(&self, project: Option<i64>, lanes: Option<Vec<String>>) -> Result<(), String> {
        let lanes = lanes.map(triage::validate).transpose()?;
        let json = |l: Vec<String>| serde_json::to_string(&l).map_err(|e| e.to_string());
        match project {
            Some(id) => self.store.lock().unwrap().set_project_lanes(id, lanes.map(json).transpose()?.as_deref()),
            None => self.set_setting("lanes", &json(lanes.unwrap_or_else(triage::default_lanes))?),
        }
    }

    /// The Lanes a board in `project` shows: its override, or the global list.
    fn board_lanes(&self, project: Option<i64>) -> Result<Vec<String>, String> {
        let own = match project {
            Some(p) => self.lanes(Some(p))?,
            None => None,
        };
        Ok(match own {
            Some(l) => l,
            None => self.lanes(None)?.unwrap_or_default(),
        })
    }

    /// The Lanes `repo`'s board shows: its Project's, or the global list.
    fn repo_lanes(&self, repo: &str) -> Result<Vec<String>, String> {
        self.board_lanes(self.repo(repo)?.and_then(|r| r.project))
    }

    /// The name of the Lane the Issue created from Finding `finding` sits in now, for its badge:
    /// its labels read live as the Project's account.
    pub fn issue_lane(&self, finding: i64) -> Result<String, String> {
        let number = issue_drafts::issue_number(self.store.lock().unwrap().conn(), finding)?
            .ok_or("This Finding has no Issue.")?;
        let pr = issue_drafts::pr_of_finding(self.store.lock().unwrap().conn(), finding)?;
        let (pr, account, _) = self.poster(&pr)?;
        let repo = &pr.repository.name_with_owner;
        let issue = github::issues(&self.spawner, &account, &[(repo.clone(), number as u64)])?
            .pop()
            .ok_or_else(|| format!("Issue #{number} is gone or out of reach."))?;
        let lanes = self.repo_lanes(repo)?;
        Ok(triage::title(&lanes, triage::lane_of(&issue.labels.nodes, &lanes)))
    }

    /// Issue `repo`#`number` for the Issues view's peek, asked as Project `project`'s account.
    pub fn project_issue_peek(&self, project: i64, repo: &str, number: u64) -> Result<IssuePeek, String> {
        let account = self.store.lock().unwrap().project_account(project)?;
        github::issue_peek(&self.spawner, &account, repo, number)
    }

    /// Opens the user's own Claude Code session in `repo`'s linked clone, prefilled to triage
    /// Issue `issue` (or, with None, the repo's queue). Desktop app by default; the terminal
    /// when the setting says so or the desktop link fails; the copy command when both fail
    /// or are off on this OS (ADR 0004).
    pub fn triage(&self, repo: &str, issue: Option<u64>) -> Result<Launch, String> {
        let clone = self.triage_clone(repo)?;
        let prompt = self.triage_prompt(repo, issue)?;
        let command = launch::copy_command(&prompt, &clone);
        if launch::DESKTOP_FOLDER_LINK && self.triage_target()? == "desktop" {
            match self.open_checked(launch::desktop(&prompt, &clone)) {
                Ok(()) => return Ok(Launch { via: "desktop", command }),
                Err(e) => self.log.write(&format!("desktop link failed, using the terminal: {e}")),
            }
        }
        if launch::HANDLE_URI {
            let mut terminal = launch::terminal(&prompt, &clone);
            terminal.current_dir(&clone);
            match self.open_checked(vec![terminal]) {
                Ok(()) => return Ok(Launch { via: "terminal", command }),
                Err(e) => self.log.write(&format!("terminal link failed, offering the command: {e}")),
            }
        }
        Ok(Launch { via: "copy", command })
    }

    /// The command "Copy command" offers for the same triage launch.
    pub fn triage_command(&self, repo: &str, issue: Option<u64>) -> Result<String, String> {
        let clone = self.triage_clone(repo)?;
        Ok(launch::copy_command(&self.triage_prompt(repo, issue)?, &clone))
    }

    /// The triage prompt for Issue `issue` (or the queue), filled in with the labels of the
    /// Lanes `repo`'s board shows.
    fn triage_prompt(&self, repo: &str, issue: Option<u64>) -> Result<String, String> {
        let name = if issue.is_some() { "triage_issue" } else { "triage_queue" };
        let (template, _) = prompts::template(&self.prompts_dir(), name)?;
        let lanes = self.repo_lanes(repo)?;
        launch::prompt(&template, issue, &lanes)
    }

    /// Where triage opens: "desktop" (default) or "terminal".
    pub fn triage_target(&self) -> Result<String, String> {
        Ok(self.setting("triage_target")?.unwrap_or_else(|| "desktop".into()))
    }

    pub fn set_triage_target(&self, target: &str) -> Result<(), String> {
        if !matches!(target, "desktop" | "terminal") {
            return Err(format!("unknown triage launch target \"{target}\""));
        }
        self.set_setting("triage_target", target)
    }

    fn triage_clone(&self, repo: &str) -> Result<PathBuf, String> {
        let repo = self.repo(repo)?.ok_or_else(|| format!("no repo {}", repo.trim()))?;
        repo.clone.filter(|c| c.is_dir()).ok_or_else(|| format!("Link a clone of {} first", repo.name))
    }

    /// Starts the first opener this system has (see `start_opener`) and waits briefly for
    /// its verdict: a non-zero exit is a failure. One still running after that has handed
    /// off; it is left detached.
    fn open_checked(&self, openers: Vec<std::process::Command>) -> Result<(), String> {
        let (program, mut child) = self.start_opener(openers)?;
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            match child.try_wait() {
                Ok(Some(s)) if s.success() => return Ok(()),
                Ok(Some(s)) => return Err(format!("{program} exited with {s}")),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(e.to_string()),
            }
        }
        reap(child);
        Ok(())
    }

    /// Opens an Inbox PR on GitHub in the default browser. Returns once the opener started.
    pub fn open_on_github(&self, pr: &str) -> Result<(), String> {
        self.open_url(&self.cached_pr(pr)?.url)
    }

    /// Opens a web page in the default browser. Only http(s): the URL may come from the page.
    pub fn open_url(&self, url: &str) -> Result<(), String> {
        let parsed = url::Url::parse(url).map_err(|e| format!("not a web link ({e}): {url}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none_or(str::is_empty) {
            return Err(format!("only http(s) links open: {url}"));
        }
        reap(self.start_opener(open::commands(parsed.as_str()))?.1);
        Ok(())
    }

    /// Opens the NOTICE and licence files bundled in `dir` (the app's resource folder), each in
    /// the system's viewer. Opens none when any is missing. They ship as `.txt` because macOS
    /// and Windows may have no app for a file without an extension.
    pub fn open_licences(&self, dir: &std::path::Path) -> Result<(), String> {
        let files = ["LICENSE.txt", "NOTICE.txt", "THIRD-PARTY-LICENSES.txt"].map(|f| dir.join(f));
        if let Some(missing) = files.iter().find(|f| !f.is_file()) {
            return Err(format!("this build has no {}", missing.display()));
        }
        for f in files {
            reap(self.start_opener(open::commands(&f))?.1);
        }
        Ok(())
    }

    /// Starts the first of `openers` (the system's ways to open a link, from the `open` crate)
    /// that exists here. An opener may outlive the app; quitting the app must not kill it.
    fn start_opener(&self, openers: Vec<std::process::Command>) -> Result<(String, std::process::Child), String> {
        let mut last = "this system has no opener for links".to_string();
        for mut cmd in openers {
            let program = cmd.get_program().to_string_lossy().into_owned();
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match self.spawner.spawn_detached(cmd) {
                Ok(child) => return Ok((program, child)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => last = format!("{program} is not installed"),
                Err(e) => return Err(format!("{program} could not start: {e}")),
            }
        }
        Err(last)
    }

    /// Starts `cmd` and returns without waiting on it.
    fn detach(&self, mut cmd: std::process::Command) -> Result<(), String> {
        let program = cmd.get_program().to_string_lossy().into_owned();
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // An opener or editor may outlive the app; quitting the app must not kill it.
        reap(self.spawner.spawn_detached(cmd).map_err(|e| format!("{program} could not start: {e}"))?);
        Ok(())
    }

    /// The command that opens a file at a line, with `{file}` and `{line}` placeholders.
    pub fn editor_command(&self) -> Result<Option<String>, String> {
        self.setting("editor_command")
    }

    pub fn set_editor_command(&self, command: &str) -> Result<(), String> {
        let command = command.trim();
        if !command.contains("{file}") {
            return Err("the editor command needs {file} (and usually {line})".into());
        }
        split_command(command)?;
        self.set_setting("editor_command", command)
    }

    /// Opens `file` (a path in the PR's diff) at `line` in the editor, through the configured
    /// command, from the repo's linked clone. The command is split on spaces outside double
    /// quotes and run without a shell, so the path is always one argument.
    pub fn open_in_editor(&self, id: &str, file: &str, line: u64) -> Result<(), String> {
        let template = self.editor_command()?.ok_or("set the editor command in Settings first")?;
        let pr = self.pr(id)?;
        let clone = self
            .repo(&pr.repository.name_with_owner)?
            .and_then(|r| r.clone)
            .filter(|c| c.is_dir())
            .ok_or_else(|| format!("{} has no linked clone", pr.repository.name_with_owner))?;
        let rel = Path::new(file);
        if file.is_empty() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            return Err(format!("\"{file}\" is not a path in the repo"));
        }
        let path = clone.join(rel);
        let path = path.to_str().ok_or("path is not valid UTF-8")?;
        let line = line.max(1).to_string();
        let mut args = split_command(&template)?.into_iter().map(|a| a.replace("{file}", path).replace("{line}", &line));
        let mut cmd = std::process::Command::new(args.next().ok_or("the editor command is empty")?);
        cmd.args(args).current_dir(&clone);
        self.detach(cmd)
    }

    /// A PR from the last poll; anything else is refused.
    fn cached_pr(&self, id: &str) -> Result<Pr, String> {
        for json in self.store.lock().unwrap().inbox()? {
            let pr: Pr = serde_json::from_str(&json).map_err(|e| format!("cached PR: {e}"))?;
            if pr.id == id {
                return Ok(pr);
            }
        }
        Err(format!("PR {id} is not in the Inbox"))
    }

    /// Remembers the sidebar entry shown (None = "No Project") for the next launch.
    pub fn select_project(&self, project: Option<i64>) -> Result<(), String> {
        let value = project.map_or("none".into(), |id| id.to_string());
        self.set_setting("inbox_project", &value)
    }

    /// Minutes between Inbox polls while the window is open.
    pub fn set_poll_minutes(&self, minutes: u32) -> Result<(), String> {
        if !(1..=60).contains(&minutes) {
            return Err("the poll interval is 1 to 60 minutes".into());
        }
        self.set_setting("inbox_poll_minutes", &minutes.to_string())
    }

    /// Changed lines (after stripping) above which a Run gets the manifest without the diff.
    pub fn large_diff_lines(&self) -> Result<u64, String> {
        Ok(self.setting("large_diff_lines")?.and_then(|v| v.parse().ok()).unwrap_or(runs::LARGE_DIFF_LINES))
    }

    pub fn set_large_diff_lines(&self, lines: u64) -> Result<(), String> {
        if lines == 0 {
            return Err("the large-diff threshold is at least 1 changed line".into());
        }
        self.set_setting("large_diff_lines", &lines.to_string())
    }

    /// The "Check for updates" setting, on by default. Off, the app makes no update request.
    pub fn check_updates(&self) -> Result<bool, String> {
        Ok(self.setting("check_updates")?.is_none_or(|v| v != "off"))
    }

    pub fn set_check_updates(&self, on: bool) -> Result<(), String> {
        self.set_setting("check_updates", if on { "on" } else { "off" })
    }

    /// How long a Run may take before it is cut off as Interrupted; 20 by default.
    /// shortcut: a fractional stored value only serves tests; the Settings page saves whole minutes.
    pub fn run_timeout_minutes(&self) -> Result<f64, String> {
        Ok(self.setting("run_timeout_minutes")?.and_then(|v| v.parse().ok()).unwrap_or(20.0))
    }

    pub fn set_run_timeout_minutes(&self, minutes: u32) -> Result<(), String> {
        if !(1..=240).contains(&minutes) {
            return Err("the review timeout is 1 to 240 minutes".into());
        }
        self.set_setting("run_timeout_minutes", &minutes.to_string())
    }

    /// Auto-review pauses while the 5-hour subscription window is above this percent; 50 by
    /// default. Subscription logins only: other logins report no such window, so never pause.
    pub fn subscription_guard(&self) -> Result<u32, String> {
        Ok(self.setting("subscription_guard")?.and_then(|v| v.parse().ok()).unwrap_or(50))
    }

    pub fn set_subscription_guard(&self, percent: u32) -> Result<(), String> {
        if !(1..=100).contains(&percent) {
            return Err("the subscription guard is 1 to 100%".into());
        }
        self.set_setting("subscription_guard", &percent.to_string())
    }

    /// While the 5-hour window, as the latest Run's agent reported it, is above the guard and
    /// has not reset yet: when it resets (Unix seconds). Manual Runs and chat never wait on this.
    fn auto_review_paused(&self) -> Result<Option<i64>, String> {
        let guard = self.subscription_guard()? as f64 / 100.0;
        let latest: Option<String> = self
            .store
            .lock()
            .unwrap()
            .conn()
            .query_row(
                "SELECT rate_limit FROM runs WHERE rate_limit IS NOT NULL ORDER BY ended_at DESC, id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok();
        let window = latest
            .and_then(|j| serde_json::from_str::<agent::RateLimit>(&j).ok())
            .and_then(|r| r.windows.get("five_hour").cloned());
        Ok(window.filter(|w| w.utilization > guard && (self.clock)().timestamp() < w.resets_at).map(|w| w.resets_at))
    }

    /// Setup checks, each naming its fix when it fails.
    pub fn doctor(&self) -> Vec<Check> {
        let roots = self.repos_folders();
        let checks = crate::doctor::run(&self.spawner, roots, self.anthropic_api_key);
        let shell = self.login_shell_failure.as_ref().map(crate::doctor::login_shell);
        self.name_login_shell(checks).into_iter().chain(shell).collect()
    }

    fn name_login_shell(&self, checks: Vec<Check>) -> Vec<Check> {
        match &self.login_shell_failure {
            Some(failure) => checks.into_iter().map(|c| crate::doctor::not_on_path(c, failure)).collect(),
            None => checks,
        }
    }

    /// The gh checks the app runs at every launch: a failed one blocks the app.
    pub fn gh_checks(&self) -> Vec<Check> {
        self.name_login_shell(crate::doctor::gh(&self.spawner))
    }

    /// The claude checks alone: a failed one says why Review and chat are unavailable.
    pub fn claude_checks(&self) -> Vec<Check> {
        self.name_login_shell(crate::doctor::claude_checks(&self.spawner).into())
    }

    /// How `claude` is logged in, or `None` when it is not.
    pub fn login_kind(&self) -> Option<crate::LoginKind> {
        crate::doctor::login_kind(&self.spawner)
    }

    /// True until setup is finished, so the UI shows the setup page until then.
    pub fn first_launch(&self) -> Result<bool, String> {
        Ok(self.setting("launched")?.is_none())
    }

    /// Setup is done: it never shows again.
    pub fn finish_setup(&self) -> Result<(), String> {
        self.set_setting("launched", "1")
    }

    /// The page hints dismissed with "Got it", sorted: the `hints_dismissed` setting.
    pub fn dismissed_hints(&self) -> Result<Vec<String>, String> {
        match self.setting("hints_dismissed")? {
            Some(json) => serde_json::from_str(&json).map_err(|e| format!("hints_dismissed setting: {e}")),
            None => Ok(Vec::new()),
        }
    }

    /// "Got it" on a page hint: it never shows again until `reset_hints`.
    pub fn dismiss_hint(&self, name: &str) -> Result<(), String> {
        let mut hints = self.dismissed_hints()?;
        if let Err(i) = hints.binary_search_by(|h| h.as_str().cmp(name)) {
            hints.insert(i, name.to_owned());
        }
        self.set_setting("hints_dismissed", &serde_json::to_string(&hints).map_err(|e| e.to_string())?)
    }

    /// "Show hints again": every page hint shows once more.
    pub fn reset_hints(&self) -> Result<(), String> {
        self.set_setting("hints_dismissed", "[]")
    }

    /// The repos the one-time first-Project notice offers to group: every repo, once there are
    /// two or more and none is in a Project. Empty when it should not show, or once dismissed.
    pub fn first_project_notice(&self) -> Result<Vec<String>, String> {
        if self.setting("first_project_notice")?.is_some() {
            return Ok(Vec::new());
        }
        let repos = self.store.lock().unwrap().repos()?;
        if repos.len() < 2 || repos.iter().any(|(_, _, project, ..)| project.is_some()) {
            return Ok(Vec::new());
        }
        Ok(repos.into_iter().map(|(_, name, ..)| name).collect())
    }

    pub fn dismiss_first_project_notice(&self) -> Result<(), String> {
        self.set_setting("first_project_notice", "dismissed")
    }

    /// The Repos folders searched for local clones: the `scan_roots` setting (a JSON array of
    /// paths), none by default.
    pub fn repos_folders(&self) -> Result<Vec<PathBuf>, String> {
        match self.setting("scan_roots")? {
            Some(json) => serde_json::from_str(&json).map_err(|e| format!("scan_roots setting: {e}")),
            None => Ok(Vec::new()),
        }
    }

    pub fn set_repos_folders(&self, roots: &[PathBuf]) -> Result<(), String> {
        if let Some(r) = roots.iter().find(|r| !r.is_absolute()) {
            return Err(format!("\"{}\" is not an absolute path", r.display()));
        }
        let json = serde_json::to_string(roots).map_err(|e| e.to_string())?;
        self.set_setting("scan_roots", &json)?;
        self.clones.lock().unwrap().take();
        Ok(())
    }

    /// `repos::find_clones` over the Repos folders, reused for `RESCAN`.
    fn found_clones(&self) -> Result<Clones, String> {
        let now = (self.clock)();
        if let Some((at, found)) = &*self.clones.lock().unwrap()
            && now - *at < RESCAN
        {
            return Ok(found.clone());
        }
        let found = repos::find_clones(&self.spawner, &self.repos_folders()?);
        *self.clones.lock().unwrap() = Some((now, found.clone()));
        Ok(found)
    }

    /// Clones under the Repos folders that aren't linked yet: of tracked repos with no linked
    /// clone, and of repos not tracked (untracked ones are left out), whether or not they have
    /// open PRs. Nothing is linked or added until the user confirms with `link_clone`.
    pub fn clone_proposals(&self) -> Result<Vec<CloneProposal>, String> {
        let repos = self.repos()?;
        let linked: Vec<&PathBuf> = repos.iter().filter_map(|r| r.clone.as_ref()).collect();
        let mut proposals = Vec::new();
        for (origin, path) in self.found_clones()? {
            if linked.contains(&&path) {
                continue;
            }
            match repos.iter().find(|r| r.name.eq_ignore_ascii_case(&origin)) {
                Some(r) if r.clone.is_none() => {
                    proposals.push(CloneProposal { repo: r.name.clone(), path, tracked: true })
                }
                Some(_) => {}
                None if !self.store.lock().unwrap().untracked(&origin)? => {
                    proposals.push(CloneProposal { repo: origin, path, tracked: false })
                }
                None => {}
            }
        }
        proposals.sort_by(|a, b| (&a.repo, &a.path).cmp(&(&b.repo, &b.path)));
        Ok(proposals)
    }

    /// Links the user's clone at `path` to `name`, once its `origin` is checked to be that repo.
    /// A repo not tracked yet is added under "No Project", with no Repo setup to ask.
    pub fn link_clone(&self, name: &str, path: &Path) -> Result<(), String> {
        let name = self.link(name, path)?;
        self.store.lock().unwrap().set_up(&name)
    }

    /// `link_clone` without marking Repo setup done; returns the repo's stored name.
    fn link(&self, name: &str, path: &Path) -> Result<String, String> {
        match repos::origin(&self.spawner, path) {
            Some(origin) if origin.eq_ignore_ascii_case(name.trim()) => {}
            _ => return Err(format!("{} is not a clone of {}", path.display(), name.trim())),
        }
        let path_str = path.to_str().ok_or_else(|| format!("{} is not valid UTF-8", path.display()))?;
        let name = match self.repo(name)? {
            Some(repo) => repo.name,
            None => {
                let name = name.trim().to_owned();
                self.store.lock().unwrap().put_repo(&name, None, &self.now())?;
                name
            }
        };
        self.store.lock().unwrap().set_clone(&name, path_str)?;
        Ok(name)
    }

    /// Tracks the repo `path` is a clone of (its `origin`) and links the clone; returns the repo.
    pub fn add_local_repo(&self, path: &Path) -> Result<String, String> {
        if !path.is_absolute() {
            return Err(format!("\"{}\" is not an absolute path", path.display()));
        }
        let origin = repos::origin(&self.spawner, path)
            .ok_or_else(|| format!("{} is not a clone of a github.com repo", path.display()))?;
        self.link_clone(&origin, path)?;
        Ok(origin)
    }

    /// Newly found repos still waiting on Repo setup, by name: repos first tracked through an
    /// Inbox PR, and clones of untracked repos under the Repos folders. Each comes with the local
    /// clone found for it, if any.
    pub fn pending_setups(&self) -> Result<Vec<PendingRepo>, String> {
        let tracked = self.store.lock().unwrap().not_set_up()?;
        let proposals = self.clone_proposals()?;
        let clone = |repo: &str| proposals.iter().find(|p| p.repo.eq_ignore_ascii_case(repo)).map(|p| p.path.clone());
        let mut pending: Vec<PendingRepo> =
            tracked.iter().map(|r| PendingRepo { repo: r.clone(), clone: clone(r), tracked: true }).collect();
        for p in proposals.iter().filter(|p| !p.tracked) {
            if !pending.iter().any(|q| q.repo.eq_ignore_ascii_case(&p.repo)) {
                pending.push(PendingRepo { repo: p.repo.clone(), clone: Some(p.path.clone()), tracked: false });
            }
        }
        pending.sort_by(|a, b| a.repo.cmp(&b.repo));
        Ok(pending)
    }

    /// Repo setup's Set up: puts `name` in `project` (None: left in "No Project"), links
    /// `clone` when given, and sets its auto-review switch; then it is never asked about again.
    pub fn set_up_repo(&self, name: &str, project: Option<i64>, clone: Option<&Path>, auto_review: bool) -> Result<(), String> {
        let mut name = match project {
            Some(p) => self.put_repo(p, name)?,
            None => match self.repo(name)? {
                Some(r) => r.name,
                None => {
                    let name = repo_name(name)?.to_owned();
                    self.store.lock().unwrap().put_repo(&name, None, &self.now())?;
                    name
                }
            },
        };
        if let Some(path) = clone {
            name = self.link(&name, path)?;
        }
        self.set_repo_auto_review(&name, auto_review)?;
        self.store.lock().unwrap().set_up(&name)
    }

    /// Repo setup's Skip: keeps the defaults (no Project, auto-review off, clone not linked) and
    /// never asks again. A clone of a repo not tracked is marked untracked instead.
    pub fn skip_repo_setup(&self, name: &str) -> Result<(), String> {
        match self.repo(name)? {
            Some(r) => self.store.lock().unwrap().set_up(&r.name),
            None => self.store.lock().unwrap().untrack_repo(repo_name(name)?),
        }
    }

    /// The logged-in accounts that can reach `name`: the ones a new Project for it may use.
    pub fn repo_accounts(&self, name: &str) -> Result<Vec<String>, String> {
        let name = repo_name(name)?;
        let reach = |login: &str| github::gh_as(&self.spawner, login, &["api", &format!("repos/{name}"), "--jq", ".full_name"]);
        Ok(self.accounts()?.into_iter().filter(|a| reach(&a.login).is_ok()).map(|a| a.login).collect())
    }

    /// The sentence beside an auto-review switch: what each new PR costs on the current login,
    /// naming the review model.
    pub fn auto_review_cost(&self) -> Result<AutoReviewCost, String> {
        let choice = self.review_model()?;
        let model = self
            .models()?
            .into_iter()
            .find(|m| m.value == choice.model)
            .map(|m| m.description.split(" · ").next().filter(|d| !d.is_empty()).unwrap_or(&m.display_name).to_owned())
            .unwrap_or(choice.model);
        let (text, guard_link) = match self.login_kind() {
            Some(crate::LoginKind::Subscription) => (
                format!(
                    "Each new PR is reviewed with {model} and uses part of your 5-hour window. Auto-review pauses above {}% of it.",
                    self.subscription_guard()?
                ),
                true,
            ),
            Some(crate::LoginKind::ApiKey | crate::LoginKind::Bedrock | crate::LoginKind::Vertex) => {
                (format!("Each new PR is reviewed with {model} and costs a review's worth of API usage."), false)
            }
            _ => (format!("Each new PR is reviewed with {model}."), false),
        };
        Ok(AutoReviewCost { text, guard_link })
    }

    /// Stops tracking a repo: it leaves its Project and drops out of the Inbox and clone scan
    /// until it is added again. Its Reviews are not deleted.
    pub fn untrack_repo(&self, name: &str) -> Result<(), String> {
        let repo = self.repo(name)?.ok_or_else(|| format!("no repo {}", name.trim()))?;
        self.store.lock().unwrap().untrack_repo(&repo.name)
    }

    /// The local git source for `name`: its linked clone, or else its cache clone, made on
    /// first use as the repo's Project account (gh's active account for "No Project").
    pub fn repo_source(&self, name: &str) -> Result<PathBuf, String> {
        let repo = self.repo(name)?.ok_or_else(|| format!("no repo {}", name.trim()))?;
        if let Some(clone) = repo.clone.filter(|c| c.is_dir()) {
            return Ok(clone);
        }
        let path = self.clones_dir().join(&repo.name);
        let _held = self.cache.lock().unwrap();
        if !path.exists() {
            let token = match repo.project {
                Some(p) => Some(github::token(&self.spawner, &self.store.lock().unwrap().project_account(p)?)?),
                None => None,
            };
            let url = format!("{}{}.git", self.github_git, repo.name);
            repos::cache_clone(&self.spawner, &url, &path, token.as_deref())?;
        }
        Ok(path)
    }

    /// Deletes every cache clone; each is made again when next needed.
    pub fn clear_cache(&self) -> Result<(), String> {
        let _held = self.cache.lock().unwrap();
        let dir = self.clones_dir();
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("remove {}: {e}", dir.display())),
            _ => Ok(()),
        }
    }

    fn clones_dir(&self) -> PathBuf {
        self.cache_dir.join("clones")
    }

    /// A PR from the Inbox cache.
    fn pr(&self, id: &str) -> Result<Pr, String> {
        let json = self.store.lock().unwrap().pr(id)?.ok_or_else(|| format!("no PR {id}"))?;
        serde_json::from_str(&json).map_err(|e| format!("cached PR: {e}"))
    }

    /// The PR's worktree, brought to its current head (fetched now), and the token of the
    /// account that reached the PR.
    fn pr_worktree(&self, pr: &Pr) -> Result<(PathBuf, String), String> {
        let name = &pr.repository.name_with_owner;
        let source = self.repo_source(name)?;
        let token = github::token(&self.spawner, &pr.account)?;
        let worktree = self.worktree_dir(pr);
        let _held = self.checkout_lock(&pr.id);
        repos::pr_worktree(&self.spawner, &source, &worktree, pr.number, &pr.base_ref_name, Some(&token))?;
        Ok((worktree, token))
    }

    /// Holds `worktrees` once no chat turn on PR `pr` runs: moving the worktree would change
    /// the files under the agent's feet. A turn starts only while holding `worktrees`.
    fn checkout_lock(&self, pr: &str) -> std::sync::MutexGuard<'_, ()> {
        loop {
            let turns = self.chat_turns.0.lock().unwrap();
            drop(self.chat_turns.1.wait_while(turns, |t| t.values().any(|(p, _)| p == pr)).unwrap());
            let held = self.worktrees.lock().unwrap();
            if !self.chat_turns.0.lock().unwrap().values().any(|(p, _)| p == pr) {
                return held;
            }
        }
    }

    /// The PR's diff, built locally from its freshly fetched head against the merge base with
    /// its base branch (a stacked PR's base is its parent's head), noise stripped.
    pub fn pr_diff(&self, id: &str) -> Result<PrDiff, String> {
        let pr = self.pr(id)?;
        let (worktree, token) = self.pr_worktree(&pr)?;
        diff::build(&self.spawner, &worktree, &format!("refs/lgtm/{}/base", pr.number), Some(&token))
    }

    fn worktree_dir(&self, pr: &Pr) -> PathBuf {
        self.cache_dir.join("worktrees").join(&pr.repository.name_with_owner).join(pr.number.to_string())
    }

    /// `path` as it is at `commit` (a full SHA from the PR's diff), or None when it isn't
    /// there. Reads the PR's worktree as `pr_diff` left it; fetches nothing new.
    pub fn pr_file(&self, id: &str, commit: &str, path: &str) -> Result<Option<String>, String> {
        commit_id(commit)?;
        let pr = self.pr(id)?;
        let worktree = self.worktree_dir(&pr);
        let token = github::token(&self.spawner, &pr.account)?;
        let found = repos::git(&self.spawner, &worktree, &["ls-tree", "-z", commit, "--", &format!(":(literal){path}")], None)?;
        if found.is_empty() {
            return Ok(None);
        }
        repos::git(&self.spawner, &worktree, &["cat-file", "blob", &format!("{commit}:{path}")], Some(&token)).map(Some)
    }

    /// The PR's files marked viewed at `head` (a full SHA from its diff).
    pub fn viewed_files(&self, id: &str, head: &str) -> Result<Vec<String>, String> {
        self.store.lock().unwrap().viewed_files(id, commit_id(head)?)
    }

    /// Marks a file of the PR's diff viewed (or not) at `head`. Marks made on an older head
    /// are cleared, so a new head starts unviewed.
    pub fn set_viewed(&self, id: &str, head: &str, file: &str, viewed: bool) -> Result<(), String> {
        let head = commit_id(head)?;
        self.pr(id)?;
        self.store.lock().unwrap().set_viewed(id, head, file, viewed)
    }

    /// The models and effort levels the installed `claude` offers.
    pub fn models(&self) -> Result<Vec<Model>, String> {
        let mut cached = self.models.lock().unwrap();
        if cached.is_none() {
            *cached = Some(agent::models(&self.spawner, &self.data_dir)?);
        }
        Ok(cached.clone().unwrap_or_default())
    }

    /// The model and effort a Review runs with unless picked otherwise (setting; `opus` and
    /// `medium` by default). A model the CLI no longer offers reads as `default`, with why.
    pub fn review_model(&self) -> Result<ModelChoice, String> {
        let alias = self.setting("review_model")?.unwrap_or_else(|| "opus".into());
        let effort = self.setting("review_effort")?.unwrap_or_else(|| "medium".into());
        let models = self.models()?;
        let (model, warning) = runs::resolve(&models, &alias)?;
        Ok(ModelChoice { model: model.value.clone(), effort: Some(effort).filter(|e| !e.is_empty()), warning })
    }

    /// Sets the default model and effort (None: the CLI's default effort).
    pub fn set_review_model(&self, model: &str, effort: Option<&str>) -> Result<(), String> {
        self.set_setting("review_model", model)?;
        self.set_setting("review_effort", effort.unwrap_or(""))
    }

    /// Spawns `claude` for a Run or a Thread with its isolation recipe.
    pub fn start_agent(&self, spec: AgentSpec) -> Result<Agent, String> {
        agent::start(&self.spawner, &self.models()?, spec)
    }

    /// Queues a manual Review of PR `id` ahead of every automatic one and returns the Run's
    /// id. A PR already queued is moved ahead instead; one being reviewed is refused.
    /// `model`/`effort` default to the review settings.
    pub fn queue_review(&self, id: &str, model: Option<&str>, effort: Option<&str>) -> Result<i64, String> {
        self.enqueue(id, model, effort, true)
    }

    /// Queues an automatic Review of PR `id` at the back, with the review settings. Refused
    /// once the user deleted the PR's Review.
    pub fn queue_auto_review(&self, id: &str) -> Result<i64, String> {
        if !self.auto_review_allowed(id)? {
            return Err("its Review was deleted, so it is not reviewed automatically".into());
        }
        self.enqueue(id, None, None, false)
    }

    fn enqueue(&self, id: &str, model: Option<&str>, effort: Option<&str>, manual: bool) -> Result<i64, String> {
        self.pr(id)?;
        let model = match model {
            Some(m) => m.to_owned(),
            None => self.setting("review_model")?.unwrap_or_else(|| "opus".into()),
        };
        let effort = match effort {
            Some(e) => e.to_owned(),
            None => self.setting("review_effort")?.unwrap_or_else(|| "medium".into()),
        };
        // "" is a saved "the CLI's default effort".
        let effort = Some(effort.as_str()).filter(|e| !e.is_empty());
        let run = runs::enqueue(self.store.lock().unwrap().conn(), id, &model, effort, manual, &self.now())?;
        *self.wake.0.lock().unwrap() = true;
        self.wake.1.notify_all();
        Ok(run)
    }

    /// Takes a queued Run off the queue; the PR reads as it did before.
    pub fn cancel_run(&self, run: i64) -> Result<(), String> {
        runs::cancel(self.store.lock().unwrap().conn(), run)
    }

    /// Stops the running Run: its agent is killed and it ends Incomplete, its partial
    /// Review kept.
    pub fn stop_run(&self, run: i64) -> Result<(), String> {
        match &*self.active.lock().unwrap() {
            Some((id, _, halt)) if *id == run => {
                let _ = halt.compare_exchange(0, runs::STOP, Ordering::SeqCst, Ordering::SeqCst);
                Ok(())
            }
            _ => Err("that review is not running".into()),
        }
    }

    /// The PR's review state as its Inbox row shows it; None reads "Not reviewed".
    pub fn review_state(&self, id: &str) -> Result<Option<inbox::RowReview>, String> {
        let polled = self.pr(id).ok();
        let paused = self.auto_review_paused()?;
        runs::row(self.store.lock().unwrap().conn(), id, polled.as_ref(), paused)
    }

    /// Stops PR `pr`'s running Run, if any, before its rows go (a merged or closed PR): it
    /// then ends with nothing left to write to. Queued Runs go with the rows.
    fn stop_pr_run(&self, pr: &str) {
        if let Some((_, _, halt)) = self.active.lock().unwrap().as_ref().filter(|a| a.1 == pr) {
            let _ = halt.compare_exchange(0, runs::STOP, Ordering::SeqCst, Ordering::SeqCst);
        }
    }

    /// True while a Run is running or a chat reply is being written (closing the window
    /// then asks first).
    pub fn busy(&self) -> bool {
        self.active.lock().unwrap().is_some() || !self.chat_turns.0.lock().unwrap().is_empty()
    }

    /// One Run as stored, in any state.
    pub fn run(&self, id: i64) -> Result<Option<review::Run>, String> {
        review::run(self.store.lock().unwrap().conn(), id)
    }

    /// The exact prompt Run `run` was given ("View prompt"); `Run::prompt_edited` says
    /// whether it came from the user's edited template.
    pub fn run_prompt(&self, run: i64) -> Result<Option<String>, String> {
        review::prompt(self.store.lock().unwrap().conn(), run)
    }

    /// A Run's progress timeline so far: the agent starting, its tool calls, Sections as
    /// they arrive, warnings and how it ended. Rows are written as they happen.
    pub fn run_progress(&self, run: i64) -> Result<Vec<review::Progress>, String> {
        review::progress(self.store.lock().unwrap().conn(), run)
    }

    /// Runs the queue's next Run (manual first, then oldest) to its end and returns its id;
    /// None when nothing is queued or the app is quitting.
    pub fn run_next(&self) -> Result<Option<i64>, String> {
        self.take(None, &|| {})
    }

    /// Runs the queue until the app quits: one Run at a time, waiting when it is empty.
    /// `on_change` is called as each Run starts and ends.
    pub fn work_queue(&self, on_change: &dyn Fn()) {
        while !self.quitting.load(Ordering::SeqCst) {
            match self.take(None, on_change) {
                Ok(Some(_)) => {
                    on_change();
                    continue;
                }
                Ok(None) => {}
                Err(e) => self.log.write(&format!("queue: {e}")),
            }
            let mut woken = self.wake.0.lock().unwrap();
            if !*woken {
                woken = self.wake.1.wait_timeout(woken, Duration::from_secs(60)).unwrap().0;
            }
            *woken = false;
        }
    }

    /// Generates a Review of PR `id` now: queues it manually, then runs it to its end
    /// (after any Run already running) and returns its id. A Run that can't get going (the
    /// PR can't be fetched, the prompt doesn't render) ends Incomplete with the reason.
    pub fn run_review(&self, id: &str, model: Option<&str>, effort: Option<&str>) -> Result<i64, String> {
        let run = self.queue_review(id, model, effort)?;
        self.take(Some(run), &|| {})?;
        Ok(run)
    }

    /// Claims `run` (or the queue's next) and runs it to its end, one Run at a time.
    fn take(&self, run: Option<i64>, on_start: &dyn Fn()) -> Result<Option<i64>, String> {
        let _one = self.queue.lock().unwrap();
        if self.quitting.load(Ordering::SeqCst) {
            return Ok(None);
        }
        // A named Run (run_review) is manual; only the queue's automatic ones wait on the guard.
        let manual_only = run.is_none() && self.auto_review_paused()?.is_some();
        let claimed = runs::claim(self.store.lock().unwrap().conn(), run, manual_only, &self.now())?;
        let Some((run, (review, pr, model, effort))) = claimed else {
            return Ok(None);
        };
        let halt = Arc::new(AtomicU8::new(0));
        {
            let mut active = self.active.lock().unwrap();
            // `shutdown` sets `quitting` before it reads `active`: one of the two sees the other.
            if self.quitting.load(Ordering::SeqCst) {
                halt.store(runs::EXIT, Ordering::SeqCst);
            }
            *active = Some((run, pr.clone(), halt.clone()));
        }
        on_start();
        self.log.write(&format!("run {run} started"));
        let timeout = Duration::from_secs_f64(self.run_timeout_minutes().unwrap_or(20.0).max(0.0) * 60.0);
        let mut out = Outcome { timeout, ..Outcome::default() };
        let driven = self.pr(&pr).and_then(|pr| {
            self.drive_run(run, review, &pr, &model, effort, &halt, Instant::now() + timeout, &mut out)
        });
        if let Err(e) = driven {
            out.error = Some(e);
        }
        out.halted = halt.load(Ordering::SeqCst);
        self.active.lock().unwrap().take();
        runs::finish(self.store.lock().unwrap().conn(), run, &out, &self.now())?;
        self.log.write(&format!("run {run} ended, finalized: {}, halted: {}", out.finalized, out.halted));
        Ok(Some(run))
    }

    fn now(&self) -> String {
        (self.clock)().to_rfc3339_opts(SecondsFormat::Secs, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn drive_run(
        &self,
        run: i64,
        review: i64,
        pr: &Pr,
        model: &str,
        effort: Option<String>,
        halt: &AtomicU8,
        deadline: Instant,
        out: &mut Outcome,
    ) -> Result<(), String> {
        let (worktree, token) = self.pr_worktree(pr)?;
        let base_ref = format!("refs/lgtm/{}/base", pr.number);
        let diff = diff::build(&self.spawner, &worktree, &base_ref, Some(&token))?;
        // Per-Run refs keep this Run's commits (and so its diff) after later pushes.
        let refs = ["head", "base"].map(|side| format!("refs/lgtm/{}/{run}/{side}", pr.number));
        repos::git(&self.spawner, &worktree, &["update-ref", &refs[0], &diff.head], None)?;
        repos::git(&self.spawner, &worktree, &["update-ref", &refs[1], &diff.base], None)?;
        let parent_head = match inbox::parent(pr).is_some() {
            true => Some(repos::git(&self.spawner, &worktree, &["rev-parse", &base_ref], None)?.trim().to_owned()),
            false => None,
        };
        let (template, edited) = prompts::template(&self.prompts_dir(), "review")?;
        let started = Started {
            diff: &diff,
            parent_head: parent_head.as_deref(),
            refs: &refs,
            prompt_edited: edited,
            diagram_version: Some(diagrams::VERSION),
        };
        runs::record_start(&mut self.store.lock().unwrap(), run, &started)?;

        // The earlier Findings to mark: those of the Review shown as this Run starts.
        let prior = review::prior(self.store.lock().unwrap().conn(), &pr.id)?;
        let vars = self.review_vars(pr, &worktree, &token, &base_ref, &diff, &prior)?;
        let prompt = prompts::render(&template, &vars)?;
        let models = self.models()?;
        let (resolved, warning) = runs::resolve(&models, model)?;
        if let Some(w) = &warning {
            review::record(self.store.lock().unwrap().conn(), run, &self.now(), "warning", None, Some(w));
        }
        // An effort the model lacks (none at all, or a fallback's) runs at the CLI's default.
        let effort = effort.filter(|e| resolved.supported_effort_levels.contains(e));
        runs::set_prompt(self.store.lock().unwrap().conn(), run, &prompt, resolved, effort.as_deref())?;

        let (listener, socket) = runs::socket(&self.data_dir, run)?;
        let (program, args) = self.mcp_relay.split_first().ok_or("no MCP relay configured")?;
        let mut args = args.to_vec();
        args.push(socket.to_str().ok_or("socket path is not valid UTF-8")?.to_owned());
        let mcp_config =
            serde_json::json!({ "mcpServers": { "review": { "command": program, "args": args } } }).to_string();
        let spec = AgentSpec {
            recipe: agent::Recipe::Run,
            cwd: worktree.clone(),
            mcp_config,
            model: resolved.value.clone(),
            effort,
            prompt,
        };
        let prior = prior.iter().map(|f| f.id).collect();
        let info = RunInfo {
            run_id: run,
            review_id: review,
            diff,
            spawner: self.spawner.clone(),
            worktree,
            token,
            prior,
        };
        let now = || (self.clock)().to_rfc3339_opts(SecondsFormat::Secs, true);
        runs::drive(&self.store, &self.spawner, &models, spec, listener, &socket, &info, &now, halt, deadline, out);
        Ok(())
    }

    /// The review prompt's variables for `pr`, whose worktree and diff are already built.
    fn review_vars(
        &self,
        pr: &Pr,
        worktree: &Path,
        token: &str,
        base_ref: &str,
        diff: &PrDiff,
        prior: &[review::Finding],
    ) -> Result<serde_json::Value, String> {
        let (body, comments) = github::pr_context(&self.spawner, &pr.account, &pr.id)?;
        let guidance = runs::guidance(&self.spawner, worktree, base_ref, token);
        let large_diff_lines = self.large_diff_lines()?;
        Ok(runs::vars(&Inputs {
            repo: &pr.repository.name_with_owner,
            number: pr.number,
            title: &pr.title,
            body: &body,
            base_ref: &pr.base_ref_name,
            head_ref: &pr.head_ref_name,
            comments: &comments,
            guidance: &guidance,
            diff,
            large_diff_lines,
            prior,
        }))
    }

    /// The PR's Review as the workspace shows it: its latest Complete Run, else its latest
    /// Incomplete one; None before any Run ended.
    pub fn review(&self, id: &str) -> Result<Option<Review>, String> {
        review::load(self.store.lock().unwrap().conn(), id)
    }

    /// The PR's ended Runs, oldest first: one timeline dot each.
    pub fn runs(&self, id: &str) -> Result<Vec<review::Run>, String> {
        review::ended_runs(self.store.lock().unwrap().conn(), id)
    }

    /// The PR's Review as Run `run` left it, to view an earlier version (or a failed one's
    /// partial Review) read-only; None when the Run isn't the PR's.
    pub fn review_at(&self, id: &str, run: i64) -> Result<Option<Review>, String> {
        review::load_run(self.store.lock().unwrap().conn(), id, run)
    }

    /// The diff Run `run` of the PR reviewed, from the commits it saved, whatever was pushed since.
    pub fn run_diff(&self, id: &str, run: i64) -> Result<PrDiff, String> {
        let shown = self.review_at(id, run)?.ok_or("That version of the Review is not one of this PR's.")?.run;
        let (Some(base), Some(head)) = (shown.base_sha, shown.head_sha) else {
            return Err("That version of the Review never got as far as its diff.".into());
        };
        let pr = self.pr(id)?;
        let token = github::token(&self.spawner, &pr.account)?;
        diff::between(&self.spawner, &self.worktree_dir(&pr), base, head, Some(&token))
    }

    /// Opens `page` (`overview` or a Section id) of the PR's Review and marks it visited.
    pub fn visit(&self, id: &str, page: &str) -> Result<Tour, String> {
        review::visit(self.store.lock().unwrap().conn(), id, page)
    }

    /// Ignores Finding `id`: it leaves the Section pages and the inline diff.
    pub fn ignore_finding(&self, id: i64) -> Result<(), String> {
        findings::set_state(self.store.lock().unwrap().conn(), id, "ignored", None)
    }

    /// Undoes `ignore_finding`.
    pub fn reopen_finding(&self, id: i64) -> Result<(), String> {
        findings::set_state(self.store.lock().unwrap().conn(), id, "open", None)
    }

    /// Rewrites Finding `id`'s text, kind or severity; it shows as "edited" from then on.
    pub fn edit_finding(&self, id: i64, edit: &FindingEdit) -> Result<(), String> {
        findings::edit(self.store.lock().unwrap().conn(), id, edit)
    }

    /// Adds the user's own Finding to the PR's Review, tagged manual; returns its id.
    pub fn add_finding(&self, id: &str, finding: &NewFinding) -> Result<i64, String> {
        findings::add(self.store.lock().unwrap().conn(), id, finding)
    }

    /// The account that posts on `pr`: its repo's Project's, else (No Project) the one that reached it.
    fn post_account(&self, pr: &Pr) -> Result<String, String> {
        let store = self.store.lock().unwrap();
        let name = &pr.repository.name_with_owner;
        let project = store.repos()?.into_iter().find(|r| r.1.eq_ignore_ascii_case(name)).and_then(|r| r.2);
        let account = store.projects()?.into_iter().find(|p| Some(p.0) == project).map(|p| p.2);
        Ok(account.unwrap_or_else(|| pr.account.clone()))
    }

    /// The PR, its posting account and whether the PR is that account's own.
    fn poster(&self, id: &str) -> Result<(Pr, String, bool), String> {
        let pr = self.pr(id)?;
        let account = self.post_account(&pr)?;
        let own = pr.author.as_ref().is_some_and(|a| a.login.eq_ignore_ascii_case(&account));
        Ok((pr, account, own))
    }

    /// The "Post to GitHub…" preview of the PR's Review, from its stored draft (made on first
    /// use). Reads GitHub only to count commits pushed since the Run; writes nothing.
    pub fn post_draft(&self, id: &str) -> Result<PostDraft, String> {
        let (pr, account, own) = self.poster(id)?;
        let mut d = posting::draft(self.store.lock().unwrap().conn(), id, &account, own)?;
        d.head_moved = pr.head_ref_oid != d.commit;
        if d.head_moved {
            let name = &pr.repository.name_with_owner;
            match github::ahead_by(&self.spawner, &account, name, &d.commit, &pr.head_ref_oid) {
                Ok(n) => d.new_commits = Some(n),
                // The warning still shows, without a count (e.g. the reviewed commit was force-pushed away).
                Err(e) => self.log.write(&format!("new-commit count: {e}")),
            }
        }
        Ok(d)
    }

    /// Stores the preview as the user left it (verdict, body, each comment's text and tick).
    pub fn save_post_draft(&self, draft: i64, edit: &DraftEdit) -> Result<(), String> {
        let pr = posting::pr_of(self.store.lock().unwrap().conn(), draft)?;
        let (_, _, own) = self.poster(&pr)?;
        posting::save(self.store.lock().unwrap().conn(), draft, edit, own)
    }

    /// Posts stored draft `draft` as one GitHub review (the user clicked Post in its preview):
    /// a pending review pinned to the reviewed commit with the ticked inline comments, then
    /// submitted with the verdict and body, as the Project's account. Refused, with nothing
    /// written, while the account has a pending review on the PR. On failure the draft stays
    /// and GitHub's error comes back as it is. Returns the review's URL.
    pub fn post_review(&self, draft: i64) -> Result<String, String> {
        let _one = self.posting.try_lock().map_err(|_| "A review is already being posted.")?;
        let pr_id = posting::pr_of(self.store.lock().unwrap().conn(), draft)?;
        let d = self.post_draft(&pr_id)?;
        posting::check(&d)?;
        if let Some((pending, started)) = github::pending_review(&self.spawner, &d.account, &pr_id)? {
            if d.pending_review.as_ref() == Some(&pending) {
                return Err(format!(
                    "An earlier post from this app left a pending review on this PR on GitHub (started {started}). \
                     Delete pending review to post again, or submit it on GitHub."
                ));
            }
            return Err(format!(
                "{} has a pending review on this PR on GitHub (started {started}). Submit or delete it on GitHub \
                 first; the app leaves it alone.",
                d.account
            ));
        }
        let threads = posting::threads(&d);
        let add = github::mutate(&self.spawner, &d.account, ADD_REVIEW, serde_json::json!({ "pr": pr_id, "sha": d.commit, "threads": threads }))
            .inspect_err(|e| {
                // GitHub's error doesn't say which thread it refused; the log keeps where each one was placed.
                let at: Vec<String> = threads
                    .iter()
                    .map(|t| {
                        let (path, side) = (t["path"].as_str().unwrap_or(""), t["side"].as_str().unwrap_or(""));
                        let start = t.get("startLine").unwrap_or(&t["line"]);
                        format!("{path}:{start}-{} {side}", t["line"])
                    })
                    .collect();
                self.log.write(&format!("review on {pr_id} at {} refused: {e}; threads: {}", d.commit, at.join(", ")));
            })?;
        let created = &add["addPullRequestReview"]["pullRequestReview"];
        let review = created["id"].as_str().ok_or("GitHub returned no review id.")?.to_owned();
        posting::set_pending(self.store.lock().unwrap().conn(), d.id, Some(&review))?;
        let mut files = Vec::new();
        for c in posting::file_comments(&d) {
            let vars = serde_json::json!({ "review": review, "path": c.path, "body": c.text });
            let thread = github::mutate(&self.spawner, &d.account, ADD_FILE_THREAD, vars)?;
            files.push(thread["addPullRequestReviewThread"]["thread"]["comments"]["nodes"][0].clone());
        }
        let submit = github::mutate(
            &self.spawner,
            &d.account,
            SUBMIT_REVIEW,
            serde_json::json!({ "review": review, "event": d.verdict, "body": d.body }),
        )?;
        let url = submit["submitPullRequestReview"]["pullRequestReview"]["url"]
            .as_str()
            .or(created["url"].as_str())
            .unwrap_or_default()
            .to_owned();
        // Inline comments come back in thread order; a count mismatch falls back to the review.
        let mut inline = created["comments"]["nodes"].as_array().cloned().unwrap_or_default();
        if inline.len() != posting::threads(&d).len() {
            inline.clear();
        }
        let (mut inline, mut files) = (inline.into_iter(), files.into_iter());
        let comments: Vec<_> = d
            .comments
            .iter()
            .filter(|c| c.ticked)
            .map(|c| if c.line.is_some() { inline.next() } else { files.next() }.unwrap_or_default())
            .collect();
        posting::posted(self.store.lock().unwrap().conn_mut(), &d, (&review, &url), &comments)?;
        self.log.write(&format!("posted review {review} on {pr_id}"));
        Ok(url)
    }

    /// Deletes the pending review a failed post of draft `draft` left on GitHub (the user
    /// clicked "Delete pending review"). Refused for any review this app did not create.
    pub fn delete_pending_review(&self, draft: i64) -> Result<(), String> {
        let _one = self.posting.try_lock().map_err(|_| "A review is being posted.")?;
        let pr_id = posting::pr_of(self.store.lock().unwrap().conn(), draft)?;
        let d = self.post_draft(&pr_id)?;
        let review = d.pending_review.ok_or("This app left no pending review on this PR.")?;
        github::mutate(&self.spawner, &d.account, DELETE_REVIEW, serde_json::json!({ "review": review }))?;
        posting::set_pending(self.store.lock().unwrap().conn(), d.id, None)?;
        self.log.write(&format!("deleted pending review {review} on {pr_id}"));
        Ok(())
    }

    /// "Copy Markdown": the PR's Review as Markdown (summary and its open Findings), or one
    /// Finding. Writes nothing.
    pub fn review_markdown(&self, id: &str, finding: Option<i64>) -> Result<String, String> {
        let repo = self.pr(id)?.repository.name_with_owner;
        posting::markdown(self.store.lock().unwrap().conn(), id, &repo, finding)
    }

    /// The "Post as comment" preview: the PR's Review (or one Finding of it) as one PR
    /// comment, from its stored draft (made on first use). Writes nothing to GitHub.
    pub fn comment_draft(&self, id: &str, finding: Option<i64>) -> Result<CommentDraft, String> {
        let (pr, account, _) = self.poster(id)?;
        let repo = &pr.repository.name_with_owner;
        posting::comment_draft(self.store.lock().unwrap().conn(), id, repo, &account, finding)
    }

    /// Stores the comment preview's text as the user left it.
    pub fn save_comment_draft(&self, draft: i64, body: &str) -> Result<(), String> {
        posting::save_comment(self.store.lock().unwrap().conn(), draft, body)
    }

    /// Posts stored comment draft `draft` as one PR conversation comment (the user clicked
    /// Post in its preview), as the Project's account; its Findings get the Posted badge.
    /// On failure the draft stays and GitHub's error comes back as it is. Returns the URL.
    pub fn post_comment(&self, draft: i64) -> Result<String, String> {
        let _one = self.posting.try_lock().map_err(|_| "A review is already being posted.")?;
        let (pr_id, finding) = posting::comment_of(self.store.lock().unwrap().conn(), draft)?;
        let d = self.comment_draft(&pr_id, finding)?;
        if d.body.trim().is_empty() {
            return Err("The comment is empty; write it first.".into());
        }
        let add = github::mutate(&self.spawner, &d.account, ADD_COMMENT, serde_json::json!({ "subject": pr_id, "body": d.body }))?;
        let node = &add["addComment"]["commentEdge"]["node"];
        let (comment, url) = (node["id"].as_str().unwrap_or_default(), node["url"].as_str().unwrap_or_default());
        posting::commented(self.store.lock().unwrap().conn_mut(), &d, (comment, url))?;
        self.log.write(&format!("posted comment {comment} on {pr_id}"));
        Ok(url.to_owned())
    }

    /// The Create issue preview for Finding `finding`, from its stored draft (made on first
    /// use): an Issue in the PR's repo, as the Project's account. Writes nothing to GitHub.
    pub fn issue_draft(&self, finding: i64) -> Result<IssueDraft, String> {
        let pr = issue_drafts::pr_of_finding(self.store.lock().unwrap().conn(), finding)?;
        let (pr, account, _) = self.poster(&pr)?;
        let repo = &pr.repository.name_with_owner;
        issue_drafts::draft(self.store.lock().unwrap().conn(), finding, &account, repo, &pr.url)
    }

    /// Stores the Create issue preview as the user left it.
    pub fn save_issue_draft(&self, draft: i64, title: &str, body: &str) -> Result<(), String> {
        issue_drafts::save(self.store.lock().unwrap().conn(), draft, title, body)
    }

    /// Creates the Issue of stored draft `draft` (the user clicked Create in its preview), in
    /// the PR's repo as the Project's account, and badges the Finding. On failure the draft
    /// stays and GitHub's error comes back as it is. Then, when the setting says so, opens
    /// Triage on the new Issue (by its number only); a triage that cannot open does not undo
    /// the Issue.
    pub fn create_issue(&self, draft: i64) -> Result<CreatedIssue, String> {
        let (issue, repo) = self.create_issue_only(draft)?;
        if self.after_create_issue()? != "triage" {
            return Ok(CreatedIssue { issue, triage: None });
        }
        let triage = self.triage(&repo, Some(issue.number as u64));
        if let Err(e) = &triage {
            self.log.write(&format!("triage on new issue #{}: {e}", issue.number));
        }
        Ok(CreatedIssue { issue, triage: Some(triage) })
    }

    /// What creating an Issue from a Finding does next: "nothing" (default) or "triage".
    pub fn after_create_issue(&self) -> Result<String, String> {
        Ok(self.setting("after_create_issue")?.unwrap_or_else(|| "nothing".into()))
    }

    pub fn set_after_create_issue(&self, then: &str) -> Result<(), String> {
        if !matches!(then, "nothing" | "triage") {
            return Err(format!("unknown after-create choice \"{then}\""));
        }
        self.set_setting("after_create_issue", then)
    }

    /// The Issue and badge of `create_issue`, and its repo, holding the posting lock.
    fn create_issue_only(&self, draft: i64) -> Result<(IssueBadge, String), String> {
        let _one = self.posting.try_lock().map_err(|_| "Something is already being posted.")?;
        let finding = issue_drafts::finding_of(self.store.lock().unwrap().conn(), draft)?;
        let d = self.issue_draft(finding)?;
        issue_drafts::check(self.store.lock().unwrap().conn(), &d)?;
        let repo = github::repo_id(&self.spawner, &d.account, &d.repo)?;
        let out = github::mutate(
            &self.spawner,
            &d.account,
            CREATE_ISSUE,
            serde_json::json!({ "repo": repo, "title": d.title, "body": d.body }),
        )?;
        let i = &out["createIssue"]["issue"];
        let badge = IssueBadge {
            number: i["number"].as_i64().ok_or("GitHub returned no Issue number.")?,
            id: i["id"].as_str().unwrap_or_default().to_owned(),
            url: i["url"].as_str().unwrap_or_default().to_owned(),
        };
        issue_drafts::created(self.store.lock().unwrap().conn_mut(), &d, &badge)?;
        self.log.write(&format!("created issue {} from finding {finding}", badge.id));
        Ok((badge, d.repo))
    }

    /// The ids of `pr`'s resolved review threads and their first comments, read live so a
    /// Posted badge can say whether its thread is resolved on GitHub.
    pub fn resolved_on_github(&self, pr: &str) -> Result<Vec<String>, String> {
        let (pr, account, _) = self.poster(pr)?;
        github::resolved_threads(&self.spawner, &account, &pr.id)
    }

    /// Clears a Finding's Posted badge (the user's call): it shows in the next preview again.
    pub fn remove_posted_badge(&self, finding: i64) -> Result<(), String> {
        posting::remove_badge(self.store.lock().unwrap().conn(), finding)
    }

    /// Deletes the PR's Review (after the user confirmed): the PR reads Not reviewed and
    /// auto-review leaves it alone from now on.
    pub fn delete_review(&self, id: &str) -> Result<(), String> {
        // Refused before chat ends, so a refusal leaves the Threads resumable; chat ends
        // before the rows go because it reads the Threads' kept sessions.
        review::deletable(self.store.lock().unwrap().conn(), id)?;
        self.end_chat(id);
        review::delete(self.store.lock().unwrap().conn(), id)?;
        self.log.write("review deleted");
        Ok(())
    }

    /// Queues an automatic Run for each polled PR now first Mine or asking the account by name
    /// for a review, not a draft. A request made only to one of its teams puts the PR in Needs
    /// my review but starts no Run: a team can be asked on every PR of a repo. Each PR gets one
    /// look: never PRs first seen with their repo (no backfill) or on the app's first poll, nor
    /// a repo switched off, nor a PR already reviewed or deleted.
    fn auto_review(&self, first_poll: bool) -> Result<(), String> {
        let unchecked: Vec<(String, String, String)> = {
            let store = self.store.lock().unwrap();
            let mut stmt = store
                .conn()
                .prepare("SELECT id, data, first_seen FROM prs WHERE in_inbox = 1 AND auto_checked = 0")
                .map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        let repos = self.repos()?;
        for (id, json, first_seen) in unchecked {
            let pr: Pr = serde_json::from_str(&json).map_err(|e| format!("cached PR: {e}"))?;
            if pr.is_draft || !(pr.viewer_did_author || pr.asked_by_name()) {
                continue;
            }
            self.store
                .lock()
                .unwrap()
                .conn()
                .execute("UPDATE prs SET auto_checked = 1 WHERE id = ?1", [&id])
                .map_err(|e| e.to_string())?;
            let repo = repos.iter().find(|r| r.name.eq_ignore_ascii_case(&pr.repository.name_with_owner));
            // RFC 3339 UTC strings at whole seconds compare in time order.
            let new = repo.is_some_and(|r| r.auto_review && first_seen > r.first_seen);
            if first_poll || !new || !self.auto_review_allowed(&id)? || self.review_state(&id)?.is_some() {
                continue;
            }
            self.queue_auto_review(&id)?;
        }
        Ok(())
    }

    /// Whether auto-review may queue this PR: not once the user deleted its Review.
    pub fn auto_review_allowed(&self, id: &str) -> Result<bool, String> {
        self.store
            .lock()
            .unwrap()
            .conn()
            .query_row("SELECT review_deleted = 0 FROM prs WHERE id = ?1", [id], |r| r.get(0))
            .map_err(|e| format!("PR {id}: {e}"))
    }

    /// The shipped default of prompt `name` (`review` or `chat`).
    pub fn default_prompt(&self, name: &str) -> Result<String, String> {
        prompts::default(name).map(str::to_owned)
    }

    /// Checks a prompt template renders against a fixture PR carrying every variable: the
    /// check a template passes before it is used or saved.
    pub fn check_prompt(&self, template: &str) -> Result<(), String> {
        prompts::check(template)
    }

    fn prompts_dir(&self) -> PathBuf {
        self.config_dir.join("prompts")
    }

    /// Prompt `name` (`review` or `chat`) as the editor shows it: the override, else the default.
    pub fn prompt(&self, name: &str) -> Result<Prompt, String> {
        prompts::load(&self.prompts_dir(), name)
    }

    /// Saves `template` as prompt `name`'s override, based on the current shipped default.
    /// Refuses a template that doesn't compile or render against the fixture PR; saving the
    /// default itself removes the override. Returns the variables the default uses that
    /// `template` dropped: a warning, the save still happens.
    pub fn save_prompt(&self, name: &str, template: &str) -> Result<Vec<String>, String> {
        prompts::save(&self.prompts_dir(), name, template, &self.longest_lanes()?)
    }

    /// The global Lanes or a Project's own, whichever fills a triage prompt's labels longest.
    fn longest_lanes(&self) -> Result<Vec<String>, String> {
        let ids: Vec<i64> = self.store.lock().unwrap().projects()?.into_iter().map(|(id, ..)| id).collect();
        let mut lists = vec![self.board_lanes(None)?];
        for id in ids {
            lists.extend(self.lanes(Some(id))?);
        }
        // Each label renders as "`label`, ".
        Ok(lists.into_iter().max_by_key(|l| l.iter().map(|s| s.chars().count() + 4).sum::<usize>()).unwrap_or_default())
    }

    /// Deletes prompt `name`'s override; Runs use the shipped default again.
    pub fn reset_prompt(&self, name: &str) -> Result<(), String> {
        prompts::reset(&self.prompts_dir(), name)
    }

    /// Dismisses the "default changed" badge: the override counts as based on today's default.
    pub fn dismiss_default_changed(&self, name: &str) -> Result<(), String> {
        prompts::dismiss_default_changed(&self.prompts_dir(), name)
    }

    /// Renders `template` as prompt `name` with PR `id`'s real variables (fetching its
    /// worktree like a Run does), guard included. Nothing is stored.
    pub fn preview_prompt(&self, name: &str, template: &str, id: &str) -> Result<String, String> {
        prompts::default(name)?;
        if prompts::LAUNCH.contains(&name) {
            return Err("Only the review and chat prompts preview against a PR.".into());
        }
        let pr = self.pr(id)?;
        let (worktree, token) = self.pr_worktree(&pr)?;
        let base_ref = format!("refs/lgtm/{}/base", pr.number);
        let diff = diff::build(&self.spawner, &worktree, &base_ref, Some(&token))?;
        let prior = review::prior(self.store.lock().unwrap().conn(), id)?;
        let mut vars = self.review_vars(&pr, &worktree, &token, &base_ref, &diff, &prior)?;
        if name == "chat" {
            // A Thread on the PR as a whole, with the Review's summary when there is one.
            let summary = self.review(id)?.and_then(|r| r.run.summary).unwrap_or_default();
            vars["pr_summary"] = summary.into();
            vars["item_kind"] = "pr".into();
        }
        prompts::render(template, &vars)
    }

    /// The model and effort new Threads start on: `sonnet`/medium unless changed.
    pub fn chat_default(&self) -> Result<ModelChoice, String> {
        Ok(ModelChoice {
            model: self.setting("chat_model")?.unwrap_or_else(|| "sonnet".into()),
            effort: Some(self.setting("chat_effort")?.unwrap_or_else(|| "medium".into())).filter(|e| !e.is_empty()),
            warning: None,
        })
    }

    pub fn set_chat_default(&self, model: &str, effort: Option<&str>) -> Result<(), String> {
        self.check_model(model, effort)?;
        self.set_setting("chat_model", model)?;
        self.set_setting("chat_effort", effort.unwrap_or(""))
    }

    /// Refuses a model the CLI doesn't offer, or an effort level that model doesn't take.
    fn check_model(&self, model: &str, effort: Option<&str>) -> Result<(), String> {
        let models = self.models()?;
        let m = models.iter().find(|m| m.value == model).ok_or_else(|| format!("claude has no model {model:?}"))?;
        match effort {
            Some(e) if !m.supported_effort_levels.iter().any(|l| l == e) => {
                Err(format!("{} has no effort level {e:?}", m.display_name))
            }
            _ => Ok(()),
        }
    }

    /// PR `id`'s Threads, its PR Thread first (made on first use). Refused, with what the
    /// Chat tab says, when the PR has no Review.
    pub fn threads(&self, id: &str) -> Result<Vec<Thread>, String> {
        let choice = self.chat_default()?;
        let store = self.store.lock().unwrap();
        chat::ensure_pr_thread(store.conn(), id, &choice.model, choice.effort.as_deref(), &self.now())?;
        let mut threads = chat::list(store.conn(), id)?;
        let starts: Vec<Option<String>> =
            threads.iter().map(|t| chat::kept(store.conn(), t.id).map(|k| k.start_head)).collect::<Result<_, _>>()?;
        drop(store);
        {
            let turns = self.chat_turns.0.lock().unwrap();
            for t in &mut threads {
                t.running = turns.contains_key(&t.id);
            }
        }
        // Stale: commits on the PR's head as last fetched that the Thread's start didn't have.
        let pr = self.pr(id)?;
        let (worktree, head) = (self.worktree_dir(&pr), format!("refs/lgtm/{}/head", pr.number));
        for (t, start) in threads.iter_mut().zip(starts) {
            if let Some(start) = start {
                let count = repos::git(&self.spawner, &worktree, &["rev-list", "--count", &format!("{start}..{head}")], None);
                t.new_commits = count.ok().and_then(|c| c.trim().parse().ok()).unwrap_or(0);
            }
        }
        Ok(threads)
    }

    /// Opens the Thread about one item of PR `id`'s shown Review (see `chat::ask` for the
    /// kinds), on the chat default model when it is new.
    pub fn ask(&self, id: &str, kind: &str, item: &str) -> Result<Thread, String> {
        let choice = self.chat_default()?;
        let store = self.store.lock().unwrap();
        let review = review::load(store.conn(), id)?.ok_or(chat::NO_REVIEW)?;
        let thread = chat::ask(store.conn(), &review, kind, item.trim(), &choice.model, choice.effort.as_deref(), &self.now())?;
        let (mut t, _) = chat::get(store.conn(), thread)?;
        t.running = self.chat_turns.0.lock().unwrap().contains_key(&t.id);
        Ok(t)
    }

    /// What was said in Thread `thread`, oldest first.
    pub fn messages(&self, thread: i64) -> Result<Vec<Message>, String> {
        chat::messages(self.store.lock().unwrap().conn(), thread)
    }

    /// Thread `thread`'s Proposals, oldest first.
    pub fn proposals(&self, thread: i64) -> Result<Vec<Proposal>, String> {
        chat::proposals(self.store.lock().unwrap().conn(), thread)
    }

    /// Applies Proposal `id` to the Review; its Finding shows "edited via chat" from then on.
    pub fn apply_proposal(&self, id: i64) -> Result<(), String> {
        chat::apply(self.store.lock().unwrap().conn(), id)
    }

    /// Discards Proposal `id`; the Review stays as it is.
    pub fn discard_proposal(&self, id: i64) -> Result<(), String> {
        chat::discard(self.store.lock().unwrap().conn(), id)
    }

    /// Overrides Thread `thread`'s model. A started Thread's live session ends; the next
    /// message resumes the conversation on the new model.
    pub fn set_thread_model(&self, thread: i64, model: &str, effort: Option<&str>) -> Result<(), String> {
        self.check_model(model, effort)?;
        if self.chat_turns.0.lock().unwrap().contains_key(&thread) {
            return Err("This Thread is still replying: wait for it, or Stop it.".into());
        }
        chat::set_model(self.store.lock().unwrap().conn(), thread, model, effort)?;
        self.sessions.lock().unwrap().remove(&thread);
        Ok(())
    }

    /// Sends `text` to Thread `thread` and returns once the reply ends (or is Stopped).
    /// Each message (the user's, then the reply's text and tool calls) is stored and passed
    /// to `on_message` as it arrives. The first message starts the Thread's session.
    pub fn send_message(&self, thread: i64, text: &str, on_message: &dyn Fn(&Message)) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Type a question first.".into());
        }
        let (_, pr) = chat::get(self.store.lock().unwrap().conn(), thread)?;
        let pr = self.pr(&pr)?;
        let worktree = self.worktree_dir(&pr);
        if !worktree.is_dir() {
            self.pr_worktree(&pr)?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        {
            // Under `worktrees`, so no checkout is under way as the turn starts.
            let _held = self.worktrees.lock().unwrap();
            let mut turns = self.chat_turns.0.lock().unwrap();
            if turns.contains_key(&thread) {
                return Err("This Thread is still replying: wait for it, or Stop it.".into());
            }
            turns.insert(thread, (pr.id.clone(), stop.clone()));
        }
        let result = self.chat_turn(thread, &pr, &worktree, text, &stop, on_message);
        self.chat_turns.0.lock().unwrap().remove(&thread);
        self.chat_turns.1.notify_all();
        result
    }

    /// Stops Thread `thread`'s reply; the Thread stays open for the next message.
    pub fn stop_turn(&self, thread: i64) -> Result<(), String> {
        match self.chat_turns.0.lock().unwrap().get(&thread) {
            Some((_, stop)) => {
                stop.store(true, Ordering::SeqCst);
                Ok(())
            }
            None => Err("This Thread is not replying.".into()),
        }
    }

    fn chat_turn(
        &self,
        thread: i64,
        pr: &Pr,
        worktree: &Path,
        text: &str,
        stop: &AtomicBool,
        on_message: &dyn Fn(&Message),
    ) -> Result<(), String> {
        let say = |role: &str, text: &str, input: Option<&serde_json::Value>| -> Result<(), String> {
            let m = chat::add_message(self.store.lock().unwrap().conn(), thread, role, text, input, &self.now())?;
            on_message(&m);
            Ok(())
        };
        say("user", text, None)?;
        let kept = chat::kept(self.store.lock().unwrap().conn(), thread)?;
        let head = repos::git(&self.spawner, worktree, &["rev-parse", "HEAD"], None)?.trim().to_owned();
        // A session that saw an older head is told the files under it changed.
        let message = match &kept.head {
            Some(old) if kept.prompt.is_some() && *old != head => format!(
                "(Since your last message the worktree moved from {old} to {head}: new commits were pushed. \
                 Files you read before may have changed; read them again before relying on them.)\n\n{text}"
            ),
            _ => text.to_owned(),
        };
        let live = self.sessions.lock().unwrap().remove(&thread);
        let session = match live {
            Some(s) => s.agent.send(&message).map(|_| s),
            // A resume that dies at once (before taking the message) is restored here.
            None => self.launch(thread, pr, worktree, &message, false).or_else(|e| match kept.session_id {
                Some(_) => {
                    self.log.write(&format!("thread {thread}: resume failed ({e}); restoring it"));
                    let s = self.launch(thread, pr, worktree, &message, true)?;
                    say("note", RESTORED, None)?;
                    Ok(s)
                }
                None => Err(e),
            }),
        };
        let mut session = session.inspect_err(|e| self.log.write(&format!("thread {thread}: {e}")))?;
        chat::set_head(self.store.lock().unwrap().conn(), thread, &head)?;
        let (mut interrupted, mut answered) = (false, false);
        loop {
            let event = session.agent.events().recv_timeout(Duration::from_millis(200));
            let resume_failed = session.resumed
                && !answered
                && !interrupted
                && match &event {
                    Ok(Event::Result(u)) => u.is_error,
                    Err(mpsc::RecvTimeoutError::Disconnected) => true,
                    _ => false,
                };
            if resume_failed {
                self.log.write(&format!("thread {thread}: its session could not be resumed; restoring it"));
                // Dropped first: its ChatServer removes the socket the new one binds.
                drop(session);
                session = self.launch(thread, pr, worktree, &message, true)?;
                say("note", RESTORED, None)?;
                continue;
            }
            match event {
                Ok(Event::Result(u)) => {
                    chat::add_usage(self.store.lock().unwrap().conn(), thread, &u)?;
                    break;
                }
                Ok(Event::Other(line)) => {
                    for (role, text, input) in chat::said(&line) {
                        answered = true;
                        say(role, &text, input.as_ref())?;
                    }
                }
                Ok(Event::RateLimit(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.log.write(&format!("thread {thread}: claude exited during a reply"));
                    return Err("The chat session ended unexpectedly; see the log.".into());
                }
            }
            if stop.load(Ordering::SeqCst) && !interrupted {
                session.agent.interrupt()?;
                interrupted = true;
            }
        }
        if interrupted {
            say("note", "Stopped.", None)?;
        }
        session.idle_since = (self.clock)();
        self.sessions.lock().unwrap().insert(thread, session);
        Ok(())
    }

    /// Brings Thread `thread`'s session up and hands it `message`: resumed when it has a kept
    /// session, else started afresh; `restore` starts afresh from the stored messages instead.
    fn launch(&self, thread: i64, pr: &Pr, worktree: &Path, message: &str, restore: bool) -> Result<Session, String> {
        let kept = chat::kept(self.store.lock().unwrap().conn(), thread)?;
        let token = github::token(&self.spawner, &pr.account)?;
        match (kept.prompt, kept.session_id) {
            (Some(prompt), _) if restore => {
                let mut earlier = chat::messages(self.store.lock().unwrap().conn(), thread)?;
                earlier.pop(); // the message being sent, stored last
                let first = chat::restored_prompt(&prompt, &earlier, message);
                let (s, (model_id, effort)) = self.spawn_thread(thread, pr, worktree, token, agent::Recipe::Thread, first)?;
                chat::relaunched(self.store.lock().unwrap().conn(), thread, &model_id, effort.as_deref())?;
                Ok(s)
            }
            (Some(_), Some(id)) => {
                let recipe = agent::Recipe::ResumeThread(id);
                let (mut s, (model_id, effort)) = self.spawn_thread(thread, pr, worktree, token, recipe, message.into())?;
                // The model may have changed since the session last ran.
                chat::relaunched(self.store.lock().unwrap().conn(), thread, &model_id, effort.as_deref())?;
                s.resumed = true;
                Ok(s)
            }
            _ => self.start_session(thread, pr, worktree, token, message),
        }
    }

    /// Starts Thread `thread`'s session with the rendered chat prompt, followed by the first
    /// message.
    fn start_session(&self, thread: i64, pr: &Pr, worktree: &Path, token: String, text: &str) -> Result<Session, String> {
        let (t, _) = chat::get(self.store.lock().unwrap().conn(), thread)?;
        let review = self.review(&pr.id)?.ok_or(chat::NO_REVIEW)?;
        let head = repos::git(&self.spawner, worktree, &["rev-parse", "HEAD"], None)?.trim().to_owned();
        let base_ref = format!("refs/lgtm/{}/base", pr.number);
        let run_diff = |run: &review::Run| match (&run.base_sha, &run.head_sha) {
            (Some(base), Some(head)) => diff::between(&self.spawner, worktree, base.clone(), head.clone(), Some(&token)),
            _ => Err("That version of the Review never got as far as its diff.".into()),
        };
        let mut vars = chat::item_vars(self.store.lock().unwrap().conn(), &pr.id, &t, &run_diff)?;
        let shared = serde_json::json!({
            "repo": pr.repository.name_with_owner, "pr_number": pr.number, "pr_title": pr.title, "head_sha": head,
            "pr_summary": review.run.summary.unwrap_or_default(),
            "repo_guidance": runs::guidance(&self.spawner, worktree, &base_ref, &token),
        });
        vars.as_object_mut().unwrap().extend(shared.as_object().unwrap().clone());
        let (template, _) = prompts::template(&self.prompts_dir(), "chat")?;
        let prompt = prompts::render(&template, &vars)?;
        let first = format!("{prompt}\n---\n\n{text}");
        let (session, (model_id, effort)) = self.spawn_thread(thread, pr, worktree, token, agent::Recipe::Thread, first)?;
        chat::started(self.store.lock().unwrap().conn(), thread, &prompt, &model_id, effort.as_deref(), &head)?;
        Ok(session)
    }

    /// Spawns Thread `thread`'s agent with `recipe`, its ChatServer, and `first` as its first
    /// message. Returns the session and the exact model and effort it runs on.
    fn spawn_thread(
        &self,
        thread: i64,
        pr: &Pr,
        worktree: &Path,
        token: String,
        recipe: agent::Recipe,
        first: String,
    ) -> Result<(Session, (String, Option<String>)), String> {
        let (t, _) = chat::get(self.store.lock().unwrap().conn(), thread)?;
        let models = self.models()?;
        let (resolved, _) = runs::resolve(&models, &t.model)?;
        let effort = t.effort.filter(|_| !resolved.supported_effort_levels.is_empty());
        let (listener, socket) = crate::mcp::listen(&self.data_dir, &format!("thread-{thread}"))?;
        let (program, args) = self.mcp_relay.split_first().ok_or("no MCP relay configured")?;
        let mut args = args.to_vec();
        args.push(socket.to_str().ok_or("socket path is not valid UTF-8")?.to_owned());
        let mcp_config = serde_json::json!({ "mcpServers": { "chat": { "command": program, "args": args } } }).to_string();
        let info = chat::ThreadInfo { thread_id: thread, pr: pr.id.clone(), spawner: self.spawner.clone(), worktree: worktree.into(), token };
        let server = chat::Server::listen(listener, socket, self.store.clone(), info);
        let spec = AgentSpec {
            recipe,
            cwd: worktree.into(),
            mcp_config,
            model: resolved.value.clone(),
            effort: effort.clone(),
            prompt: first,
        };
        let agent = agent::start(&self.spawner, &models, spec)?;
        let session = Session { pr: pr.id.clone(), agent, _server: server, resumed: false, idle_since: (self.clock)() };
        Ok((session, (resolved.resolved_model.clone(), effort)))
    }

    /// Ends the processes of Thread sessions idle for 10 minutes; the next message resumes
    /// them. Called every minute.
    pub fn end_idle_chats(&self) {
        let now = (self.clock)();
        // Dropping a Session closes its agent's stdin: the CLI exits on its own, session saved.
        self.sessions.lock().unwrap().retain(|_, s| now - s.idle_since < CHAT_IDLE);
    }

    /// The user left PR `pr`: its idle Thread sessions end (a reply in progress finishes first).
    pub fn leave_pr(&self, pr: &str) {
        self.sessions.lock().unwrap().retain(|_, s| s.pr != pr);
    }

    /// Deletes Thread `thread` with its messages, Proposals and kept CLI session; what an
    /// applied Proposal changed stays. A deleted PR Thread comes back empty when next listed.
    pub fn delete_thread(&self, thread: i64) -> Result<(), String> {
        if self.chat_turns.0.lock().unwrap().contains_key(&thread) {
            return Err("This Thread is still replying: Stop it first.".into());
        }
        self.sessions.lock().unwrap().remove(&thread);
        let (_, pr) = chat::get(self.store.lock().unwrap().conn(), thread)?;
        let kept = chat::kept(self.store.lock().unwrap().conn(), thread)?;
        if let (Some(id), Ok(pr)) = (kept.session_id, self.pr(&pr)) {
            self.remove_session_files(&pr, &id);
        }
        chat::delete(self.store.lock().unwrap().conn(), thread)
    }

    /// The command that continues Thread `thread` in a terminal, on its own branch.
    pub fn thread_terminal_command(&self, thread: i64) -> Result<String, String> {
        let (_, pr) = chat::get(self.store.lock().unwrap().conn(), thread)?;
        let kept = chat::kept(self.store.lock().unwrap().conn(), thread)?;
        let id = kept.session_id.ok_or("Send a message first: this Thread has no session yet.")?;
        Ok(chat::terminal_command(&self.worktree_dir(&self.pr(&pr)?), &id))
    }

    fn remove_session_files(&self, pr: &Pr, id: &str) {
        let [file, dir] = chat::session_files(&self.home, &self.worktree_dir(pr), id);
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ends PR `pr`'s chat sessions before its Threads go: replies in progress are Stopped,
    /// idle agents killed with their ChatServers.
    fn end_chat(&self, pr: &str) {
        // The CLI keeps each session under the user's home; it goes with the Thread.
        if let Ok(found) = self.pr(pr) {
            let ids = chat::session_ids(self.store.lock().unwrap().conn(), pr).unwrap_or_default();
            for id in ids {
                self.remove_session_files(&found, &id);
            }
        }
        for (_, stop) in self.chat_turns.0.lock().unwrap().values().filter(|t| t.0 == pr) {
            stop.store(true, Ordering::SeqCst);
        }
        self.sessions.lock().unwrap().retain(|_, s| {
            if s.pr == pr {
                s.agent.kill();
            }
            s.pr != pr
        });
    }

    /// Kills every child with what it started; the running Run ends Interrupted and queued ones
    /// stay queued for the next launch. Called when the window closes.
    pub fn shutdown(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        if let Some((_, _, halt)) = &*self.active.lock().unwrap() {
            let _ = halt.compare_exchange(0, runs::EXIT, Ordering::SeqCst, Ordering::SeqCst);
        }
        *self.wake.0.lock().unwrap() = true;
        self.wake.1.notify_all();
        self.spawner.kill_all();
        self.log.write("quit");
    }
}

/// A full 40-hex commit SHA.
/// Creates a pending review (no event) pinned to the reviewed commit, with its inline comments.
// shortcut: the first 100 comments come back for badges; past that the rest link to the review.
const CREATE_ISSUE: &str = "mutation($repo: ID!, $title: String!, $body: String) { \
    createIssue(input: { repositoryId: $repo, title: $title, body: $body }) { issue { id number url } } }";

const ADD_REVIEW: &str = "mutation($pr: ID!, $sha: GitObjectID!, $threads: [DraftPullRequestReviewThread]) { \
    addPullRequestReview(input: { pullRequestId: $pr, commitOID: $sha, threads: $threads }) { \
    pullRequestReview { id url comments(first: 100) { nodes { id url path } } } } }";

/// Adds one file-level comment to the pending review.
const ADD_FILE_THREAD: &str = "mutation($review: ID!, $path: String!, $body: String!) { \
    addPullRequestReviewThread(input: { pullRequestReviewId: $review, path: $path, body: $body, subjectType: FILE }) { \
    thread { id comments(first: 1) { nodes { id url } } } } }";

/// Deletes a pending review; only ever one this app created.
const DELETE_REVIEW: &str = "mutation($review: ID!) { \
    deletePullRequestReview(input: { pullRequestReviewId: $review }) { pullRequestReview { id } } }";

const SUBMIT_REVIEW: &str = "mutation($review: ID!, $event: PullRequestReviewEvent!, $body: String) { \
    submitPullRequestReview(input: { pullRequestReviewId: $review, event: $event, body: $body }) { \
    pullRequestReview { id url } } }";

const ADD_COMMENT: &str = "mutation($subject: ID!, $body: String!) { \
    addComment(input: { subjectId: $subject, body: $body }) { commentEdge { node { id url } } } }";

/// Waits on a detached child off-thread, so it never lingers as a zombie.
fn reap(mut child: std::process::Child) {
    std::thread::spawn(move || child.wait());
}

fn commit_id(commit: &str) -> Result<&str, String> {
    match commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        true => Ok(commit),
        false => Err(format!("\"{commit}\" is not a commit id")),
    }
}

fn project_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() { Err("a project needs a name".into()) } else { Ok(name) }
}

/// `owner/repo`, trimmed. Only GitHub's name characters, so it can't reach another endpoint.
fn repo_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let part = |p: &str| {
        !p.is_empty() && !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    match name.split_once('/') {
        Some((owner, repo)) if part(owner) && part(repo) => Ok(name),
        _ => Err(format!("\"{name}\" is not owner/repo")),
    }
}

/// Splits a command template on whitespace outside double quotes, dropping the quotes.
/// Backslashes are literal, so Windows paths like `"C:\Program Files\x\code.cmd"` survive.
fn split_command(command: &str) -> Result<Vec<String>, String> {
    let (mut args, mut arg, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for c in command.chars() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if std::mem::take(&mut started) {
                    args.push(std::mem::take(&mut arg));
                }
            }
            c => {
                arg.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("the editor command has an unclosed quote".into());
    }
    if started {
        args.push(arg);
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    #[test]
    fn split_command_keeps_quoted_windows_paths_whole() {
        let args = super::split_command(r#""C:\Program Files\VS Code\code.cmd"  -g "{file}:{line}" """#).unwrap();
        assert_eq!(args, [r"C:\Program Files\VS Code\code.cmd", "-g", "{file}:{line}", ""]);
    }
}
