//! GitHub, through `gh`. Accounts are read from `gh auth status` on every call, never
//! stored. A call as an account gets that account's token in its own env (`GH_TOKEN`);
//! the global active account is never switched.

use serde::Serialize;
use serde_json::Value;

use crate::{
    inbox::{ClosingIssue, Label, Pr},
    log::redact,
    spawn::Spawner,
    triage::TriageIssue,
};

const HOST: &str = "github.com";
/// Inherited env that would pick the account instead of us.
pub const ACCOUNT_VARS: &[&str] = &["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN", "GH_HOST"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Account {
    pub login: String,
    /// gh's active account in the user's terminal; the app never changes it.
    pub active: bool,
    /// gh reports the stored token as working.
    pub ok: bool,
}

pub fn accounts(spawner: &Spawner) -> Result<Vec<Account>, String> {
    let jq = format!(r#".hosts["{HOST}"][]? | [.login, .active, .state] | @tsv"#);
    let out = gh(spawner, &["auth", "status", "--hostname", HOST, "--json", "hosts", "--jq", &jq], None)?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            let (login, active, state) = (f.next()?, f.next()?, f.next()?);
            Some(Account { login: login.into(), active: active == "true", ok: state == "success" })
        })
        .collect())
}

/// Runs `gh <args>` as `login`. Fails, never falls back, when `login` is not logged in.
pub fn gh_as(spawner: &Spawner, login: &str, args: &[&str]) -> Result<String, String> {
    gh(spawner, args, Some(&token(spawner, login)?))
}

/// `login`'s github.com token, for a child that must act as that account.
pub fn token(spawner: &Spawner, login: &str) -> Result<String, String> {
    let token = gh(spawner, &["auth", "token", "--hostname", HOST, "--user", login], None)
        .map_err(|_| format!("account {login} unavailable: run `gh auth login`"))?;
    Ok(token.trim().to_owned())
}

/// The Inbox search: every open PR involving `login`, all pages.
const INBOX_QUERY: &str = r#"query($q: String!, $endCursor: String) {
  search(query: $q, type: ISSUE, first: 50, after: $endCursor) {
    pageInfo { hasNextPage endCursor }
    nodes { ... on PullRequest {
      id number title url isDraft updatedAt viewerDidAuthor
      repository { nameWithOwner defaultBranchRef { name } } author { login }
      headRefOid baseRefName headRefName isCrossRepository
      additions deletions changedFiles mergeable reviewDecision
      statusCheckRollup { state }
      reviewRequests(first: 10) { nodes { requestedReviewer { __typename ... on User { login } ... on Team { slug } } } }
      viewerLatestReview { state submittedAt commit { oid } }
      closingIssuesReferences(first: 5) { nodes { number title state url repository { nameWithOwner } labels(first: 10) { nodes { name color } } } }
      stack { number size baseRefName entries(first: 50) { nodes { position pullRequest { id number state isDraft headRefName baseRefName headRefOid url } } } }
      stackEntry { position }
      baseRef { associatedPullRequests(states: OPEN, first: 1) { nodes { id number url headRefOid } } }
    } }
  }
}"#;

/// The PRs `login` authored, is asked to review, or has reviewed (not ones only commented on or
/// mentioned in). One search each, since GitHub's search can't OR across qualifiers; a PR
/// matching several is kept once. PRs come back with `account` = `login`.
pub fn inbox_search(spawner: &Spawner, login: &str) -> Result<Vec<Pr>, String> {
    let mut prs: Vec<Pr> = Vec::new();
    for qualifier in ["author:@me", "review-requested:@me", "reviewed-by:@me"] {
        let review_requested = qualifier == "review-requested:@me";
        for pr in search(spawner, login, qualifier)? {
            match prs.iter_mut().find(|p| p.id == pr.id) {
                Some(known) => known.review_requested |= review_requested,
                None => prs.push(Pr { review_requested, ..pr }),
            }
        }
    }
    Ok(prs)
}

fn search(spawner: &Spawner, login: &str, qualifier: &str) -> Result<Vec<Pr>, String> {
    let query = format!("query={INBOX_QUERY}");
    let q = format!("q=is:pr is:open archived:false {qualifier}");
    let args = ["api", "graphql", "--paginate", "-F", &q, "-f", &query];
    let token = token(spawner, login)?;
    let (ok, stdout, stderr) = run(spawner, &args, Some(&token))?;
    // gh exits 1 on partial errors (e.g. one inaccessible node) but still prints the data.
    if !ok && !stdout.contains("\"data\"") {
        return Err(format!("search as {login}: {}", redact(stderr.lines().next().unwrap_or("gh failed").trim())));
    }
    let mut prs = Vec::new();
    // --paginate prints one JSON document per page.
    for page in serde_json::Deserializer::from_str(&stdout).into_iter::<Value>() {
        let page = page.map_err(|e| format!("search as {login}: {e}"))?;
        let Some(nodes) = page.pointer("/data/search/nodes").and_then(Value::as_array) else {
            let msg = page.pointer("/errors/0/message").and_then(Value::as_str).unwrap_or(&stderr);
            return Err(format!("search as {login}: {}", redact(msg.lines().next().unwrap_or("gh failed"))));
        };
        for node in nodes.iter().filter(|n| n.get("id").is_some()) {
            let mut pr: Pr = serde_json::from_value(node.clone()).map_err(|e| format!("search as {login}: {e}"))?;
            pr.account = login.into();
            prs.push(pr);
        }
    }
    Ok(prs)
}

/// Of the PRs `ids` (node ids), the ones merged, closed or gone (deleted, or out of `login`'s
/// reach), in one query as `login`.
pub fn ended_prs(spawner: &Spawner, login: &str, ids: &[String]) -> Result<Vec<String>, String> {
    let query = "query=query($ids: [ID!]!) { nodes(ids: $ids) { ... on PullRequest { id state } } }";
    let id_args: Vec<String> = ids.iter().map(|id| format!("ids[]={id}")).collect();
    let mut args = vec!["api", "graphql", "-f", query];
    for a in &id_args {
        args.extend(["-f", a.as_str()]);
    }
    let (_, stdout, stderr) = run(spawner, &args, Some(&token(spawner, login)?))?;
    // A gone id is a null node plus a NOT_FOUND error, and gh exits 1 while printing the data.
    let failed = |msg: &str| format!("PR states as {login}: {}", redact(msg.lines().next().unwrap_or("gh failed").trim()));
    let page: Value = serde_json::from_str(&stdout).map_err(|_| failed(&stderr))?;
    let nodes = page.pointer("/data/nodes").and_then(Value::as_array).filter(|n| n.len() == ids.len()).ok_or_else(|| {
        failed(page.pointer("/errors/0/message").and_then(Value::as_str).unwrap_or("no nodes in GitHub's reply"))
    })?;
    Ok(ids
        .iter()
        .zip(nodes)
        .filter(|(_, n)| n.get("state").and_then(Value::as_str) != Some("OPEN"))
        .map(|(id, _)| id.clone())
        .collect())
}

/// A check that failed on a PR's head, for the CI hover.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FailingCheck {
    pub name: String,
    pub url: Option<String>,
}

const CHECKS_QUERY: &str = r#"query($id: ID!) { node(id: $id) { ... on PullRequest { statusCheckRollup {
  contexts(first: 100) { nodes { __typename
    ... on CheckRun { name conclusion detailsUrl }
    ... on StatusContext { context state targetUrl } } } } } } }"#;

/// The failing checks of PR `id`, as `login`. Fetched on hover, not in the poll query.
// shortcut: first 100 checks only; page through `contexts` if a repo ever runs more.
pub fn failing_checks(spawner: &Spawner, login: &str, id: &str) -> Result<Vec<FailingCheck>, String> {
    let (query, id) = (format!("query={CHECKS_QUERY}"), format!("id={id}"));
    let out = gh_as(spawner, login, &["api", "graphql", "-f", &query, "-f", &id])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("checks: {e}"))?;
    let nodes = page.pointer("/data/node/statusCheckRollup/contexts/nodes").and_then(Value::as_array);
    let text = |n: &Value, k: &str| n.get(k).and_then(Value::as_str).map(str::to_owned);
    Ok(nodes
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let (name, outcome, url) = match text(n, "__typename").as_deref() {
                Some("CheckRun") => (text(n, "name"), text(n, "conclusion"), text(n, "detailsUrl")),
                _ => (text(n, "context"), text(n, "state"), text(n, "targetUrl")),
            };
            let failed = matches!(
                outcome.as_deref(),
                Some("FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE")
            );
            failed.then(|| FailingCheck { name: name.unwrap_or_default(), url })
        })
        .collect())
}

/// PR `id`'s description, as `login`.
pub fn pr_body(spawner: &Spawner, login: &str, id: &str) -> Result<String, String> {
    let query = "query=query($id: ID!) { node(id: $id) { ... on PullRequest { body } } }";
    let out = gh_as(spawner, login, &["api", "graphql", "-f", query, "-f", &format!("id={id}")])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("PR body: {e}"))?;
    Ok(page.pointer("/data/node/body").and_then(Value::as_str).unwrap_or_default().to_owned())
}

const ISSUE_FIELDS: &str = "number title state url repository { nameWithOwner } labels(first: 10) { nodes { name color } }";

/// The Issues `refs` (owner/name, number) in one query as `login`, in order; numbers that are
/// PRs, gone or out of reach are left out. Owner and name must be plain (see `closing_refs`).
pub fn issues(spawner: &Spawner, login: &str, refs: &[(String, u64)]) -> Result<Vec<ClosingIssue>, String> {
    let mut fields = String::new();
    for (i, (repo, n)) in refs.iter().enumerate() {
        let (owner, name) = repo.split_once('/').ok_or("bad repo")?;
        fields += &format!("i{i}: repository(owner: \"{owner}\", name: \"{name}\") {{ issue(number: {n}) {{ {ISSUE_FIELDS} }} }} ");
    }
    let query = format!("query=query {{ {fields}}}");
    // A missing repo or Issue is a null plus an error, and gh exits 1 while printing the data.
    let (_, stdout, stderr) = run(spawner, &["api", "graphql", "-f", &query], Some(&token(spawner, login)?))?;
    let page: Value = serde_json::from_str(&stdout)
        .map_err(|_| format!("Issues: {}", redact(stderr.lines().next().unwrap_or("gh failed").trim())))?;
    Ok((0..refs.len())
        .filter_map(|i| page.pointer(&format!("/data/i{i}/issue")).filter(|v| !v.is_null()))
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect())
}

/// What the Issue peek shows beyond its chip.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssuePeek {
    pub number: u64,
    pub title: String,
    /// OPEN or CLOSED.
    pub state: String,
    pub url: String,
    pub labels: Vec<Label>,
    pub assignees: Vec<String>,
    /// The body's first five lines.
    pub body: String,
    /// The body goes on past them.
    pub more: bool,
}

/// Issue `repo`#`number`, as `login`, for the peek.
pub fn issue_peek(spawner: &Spawner, login: &str, repo: &str, number: u64) -> Result<IssuePeek, String> {
    let (owner, name) = repo.split_once('/').ok_or_else(|| format!("not owner/name: {repo}"))?;
    let query = "query=query($owner: String!, $name: String!, $n: Int!) { repository(owner: $owner, name: $name) { \
        issue(number: $n) { number title state url labels(first: 10) { nodes { name color } } \
        assignees(first: 10) { nodes { login } } body } } }";
    let (owner, name, n) = (format!("owner={owner}"), format!("name={name}"), format!("n={number}"));
    let out = gh_as(spawner, login, &["api", "graphql", "-f", query, "-f", &owner, "-f", &name, "-F", &n])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("Issue: {e}"))?;
    let i = page.pointer("/data/repository/issue").filter(|v| !v.is_null()).ok_or(format!("no Issue {repo}#{number}"))?;
    let s = |k: &str| i[k].as_str().unwrap_or_default().to_owned();
    let nodes = |k: &str| i[k]["nodes"].as_array().cloned().unwrap_or_default();
    let body = s("body");
    let lines: Vec<&str> = body.lines().collect();
    Ok(IssuePeek {
        number,
        title: s("title"),
        state: s("state"),
        url: s("url"),
        labels: nodes("labels").into_iter().filter_map(|l| serde_json::from_value(l).ok()).collect(),
        assignees: nodes("assignees").iter().filter_map(|a| a["login"].as_str().map(str::to_owned)).collect(),
        body: lines.iter().take(5).copied().collect::<Vec<_>>().join("\n"),
        more: lines.len() > 5,
    })
}

const ISSUE_SEARCH_QUERY: &str = r#"query($q: String!, $endCursor: String) {
  search(query: $q, type: ISSUE, first: 100, after: $endCursor) {
    pageInfo { hasNextPage endCursor }
    nodes { ... on Issue { number title url updatedAt repository { nameWithOwner } labels(first: 20) { nodes { name color } } } }
  }
}"#;

/// Every open Issue in `repos` (owner/name), recently updated first, as `login`. Repos go in
/// as few searches as GitHub's 256-character query limit allows.
// shortcut: GitHub's search returns at most 1,000 results per query; split the repos further if a Project ever has more open Issues.
pub fn issue_search(spawner: &Spawner, login: &str, repos: &[String]) -> Result<Vec<TriageIssue>, String> {
    const BASE: &str = "is:issue is:open archived:false sort:updated-desc";
    let mut queries: Vec<String> = Vec::new();
    for repo in repos {
        let term = format!(" repo:{repo}");
        match queries.last_mut() {
            Some(q) if q.len() + term.len() <= 256 => q.push_str(&term),
            _ => queries.push(format!("{BASE}{term}")),
        }
    }
    let token = token(spawner, login)?;
    let query = format!("query={ISSUE_SEARCH_QUERY}");
    let failed = |msg: &str| format!("Issues as {login}: {}", redact(msg.lines().next().unwrap_or("gh failed").trim()));
    let mut issues = Vec::new();
    for q in queries {
        let q = format!("q={q}");
        let (ok, stdout, stderr) = run(spawner, &["api", "graphql", "--paginate", "-F", &q, "-f", &query], Some(&token))?;
        // gh exits 1 on partial errors (a repo out of reach) but still prints the data.
        if !ok && !stdout.contains("\"data\"") {
            return Err(failed(&stderr));
        }
        // --paginate prints one JSON document per page.
        for page in serde_json::Deserializer::from_str(&stdout).into_iter::<Value>() {
            let page = page.map_err(|e| failed(&e.to_string()))?;
            let nodes = page.pointer("/data/search/nodes").and_then(Value::as_array).ok_or_else(|| {
                failed(page.pointer("/errors/0/message").and_then(Value::as_str).unwrap_or(&stderr))
            })?;
            for node in nodes.iter().filter(|n| n.get("number").is_some()) {
                issues.push(serde_json::from_value(node.clone()).map_err(|e| failed(&e.to_string()))?);
            }
        }
    }
    Ok(issues)
}

/// The pending review `login` has on PR `id` (only its author can see one): its id and
/// when it was started. Read-only.
pub fn pending_review(spawner: &Spawner, login: &str, id: &str) -> Result<Option<(String, String)>, String> {
    let query = "query=query($id: ID!) { node(id: $id) { ... on PullRequest { \
        reviews(states: [PENDING], first: 1) { nodes { id createdAt } } } } }";
    let out = gh_as(spawner, login, &["api", "graphql", "-f", query, "-f", &format!("id={id}")])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("pending review: {e}"))?;
    let nodes = page.pointer("/data/node/reviews/nodes").and_then(Value::as_array).ok_or("pending review: no PR in GitHub's reply")?;
    let s = |n: &Value, k: &str| n[k].as_str().unwrap_or_default().to_owned();
    Ok(nodes.first().map(|n| (s(n, "id"), s(n, "createdAt"))))
}

/// How many commits `head` is ahead of `base` in `repo`, as `login`. Read-only.
pub fn ahead_by(spawner: &Spawner, login: &str, repo: &str, base: &str, head: &str) -> Result<u64, String> {
    let path = format!("repos/{repo}/compare/{base}...{head}");
    let out = gh_as(spawner, login, &["api", &path, "--jq", ".ahead_by"])?;
    out.trim().parse().map_err(|_| format!("compare: not a count: {}", out.trim()))
}

/// The node id of `repo` (owner/name), as `login`. Read-only.
pub fn repo_id(spawner: &Spawner, login: &str, repo: &str) -> Result<String, String> {
    let (owner, name) = repo.split_once('/').ok_or_else(|| format!("{repo} is not owner/name"))?;
    let query = "query=query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { id } }";
    let args = ["api", "graphql", "-f", query, "-f", &format!("owner={owner}"), "-f", &format!("name={name}")];
    let page: Value = serde_json::from_str(&gh_as(spawner, login, &args)?).map_err(|e| format!("repository: {e}"))?;
    page.pointer("/data/repository/id").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("{login} cannot see {repo}"))
}

/// Sends one GraphQL mutation as `login`; the request goes on stdin so nested inputs keep
/// their JSON types. Returns `data`, or GitHub's error as it gave it.
pub fn mutate(spawner: &Spawner, login: &str, query: &str, variables: Value) -> Result<Value, String> {
    let body = serde_json::json!({ "query": query, "variables": variables }).to_string();
    let token = token(spawner, login)?;
    let out = spawner
        .output_input(
            "gh",
            &["api", "graphql", "--input", "-"],
            |cmd| {
                for var in ACCOUNT_VARS {
                    cmd.env_remove(var);
                }
                cmd.env("GH_TOKEN", &token);
            },
            Some(body.as_bytes()),
        )
        .map_err(|e| format!("gh could not start: {e}"))?;
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let page: Option<Value> = serde_json::from_str(&stdout).ok();
    if let Some(msg) = page.as_ref().and_then(|p| p.pointer("/errors/0/message")).and_then(Value::as_str) {
        return Err(redact(msg));
    }
    match page.and_then(|mut p| p.get_mut("data").map(Value::take)) {
        Some(data) if out.status.success() && !data.is_null() => Ok(data),
        _ => {
            let e = redact(stderr.trim());
            Err(if e.is_empty() { "gh failed with no message".into() } else { e })
        }
    }
}

fn gh(spawner: &Spawner, args: &[&str], token: Option<&str>) -> Result<String, String> {
    let (ok, stdout, stderr) = run(spawner, args, token)?;
    if !ok {
        return Err(redact(stderr.lines().next().unwrap_or("gh failed").trim()));
    }
    Ok(stdout)
}

/// (exited 0, stdout, stderr).
fn run(spawner: &Spawner, args: &[&str], token: Option<&str>) -> Result<(bool, String, String), String> {
    let out = spawner
        .output_with("gh", args, |cmd| {
            for var in ACCOUNT_VARS {
                cmd.env_remove(var);
            }
            if let Some(token) = token {
                cmd.env("GH_TOKEN", token);
            }
        })
        .map_err(|e| format!("gh could not start: {e}"))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((out.status.success(), text(&out.stdout), text(&out.stderr)))
}

/// A comment already on a PR, as the review prompt lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrComment {
    /// GitHub login, `[bot]` appended for bots.
    pub author: String,
    /// `path:line` or `path:start-end` for an inline comment; empty for a PR-level one.
    pub location: String,
    pub body: String,
    #[serde(skip)]
    pub at: String,
}

const RESOLVED_QUERY: &str = r#"query($id: ID!) { node(id: $id) { ... on PullRequest {
  reviewThreads(first: 100) { nodes { id isResolved comments(first: 1) { nodes { id } } } }
} } }"#;

/// The ids of PR `id`'s resolved review threads and of each one's first comment: a Posted
/// badge holds one or the other.
// shortcut: first 100 threads; page through them if PRs ever carry more.
pub fn resolved_threads(spawner: &Spawner, login: &str, id: &str) -> Result<Vec<String>, String> {
    let (query, id) = (format!("query={RESOLVED_QUERY}"), format!("id={id}"));
    let out = gh_as(spawner, login, &["api", "graphql", "-f", &query, "-f", &id])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("Review threads: {e}"))?;
    let threads = page.pointer("/data/node/reviewThreads/nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ids = Vec::new();
    for t in threads.iter().filter(|t| t["isResolved"] == true) {
        ids.extend(t["id"].as_str().map(str::to_owned));
        ids.extend(t.pointer("/comments/nodes/0/id").and_then(Value::as_str).map(str::to_owned));
    }
    Ok(ids)
}

const CONTEXT_QUERY: &str = r#"query($id: ID!) { node(id: $id) { ... on PullRequest {
  body
  comments(first: 100) { nodes { author { __typename login } body createdAt } }
  reviews(first: 100) { nodes { author { __typename login } body submittedAt } }
  reviewThreads(first: 100) { nodes { comments(first: 50) { nodes {
    author { __typename login } body path line startLine originalLine createdAt } } } }
} } }"#;

/// PR `id`'s description and the human and bot comments on it (PR comments, review bodies,
/// inline review comments), oldest first, as `login`.
// shortcut: first 100 of each kind (50 per review thread); page through them if PRs ever carry more.
pub fn pr_context(spawner: &Spawner, login: &str, id: &str) -> Result<(String, Vec<PrComment>), String> {
    let (query, id) = (format!("query={CONTEXT_QUERY}"), format!("id={id}"));
    let out = gh_as(spawner, login, &["api", "graphql", "-f", &query, "-f", &id])?;
    let page: Value = serde_json::from_str(&out).map_err(|e| format!("PR comments: {e}"))?;
    let pr = page.pointer("/data/node").ok_or("PR comments: no PR in GitHub's reply")?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let author = |c: &Value| {
        let a = &c["author"];
        match a.get("login").and_then(Value::as_str) {
            Some(l) if a["__typename"] == "Bot" => format!("{l}[bot]"),
            Some(l) => l.to_owned(),
            None => "ghost".into(),
        }
    };
    let nodes = |v: &Value| v.get("nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut comments = Vec::new();
    for c in nodes(&pr["comments"]) {
        comments.push(PrComment { author: author(&c), location: String::new(), body: s(&c, "body"), at: s(&c, "createdAt") });
    }
    for r in nodes(&pr["reviews"]).into_iter().filter(|r| !s(r, "body").trim().is_empty()) {
        comments.push(PrComment { author: author(&r), location: String::new(), body: s(&r, "body"), at: s(&r, "submittedAt") });
    }
    for c in nodes(&pr["reviewThreads"]).iter().flat_map(|t| nodes(&t["comments"])) {
        let line = c["line"].as_u64().or(c["originalLine"].as_u64());
        let location = match (c["startLine"].as_u64(), line) {
            (Some(start), Some(end)) if start != end => format!("{}:{start}-{end}", s(&c, "path")),
            (_, Some(line)) => format!("{}:{line}", s(&c, "path")),
            _ => s(&c, "path"),
        };
        comments.push(PrComment { author: author(&c), location, body: s(&c, "body"), at: s(&c, "createdAt") });
    }
    comments.sort_by(|a, b| a.at.cmp(&b.at));
    Ok((s(pr, "body"), comments))
}
