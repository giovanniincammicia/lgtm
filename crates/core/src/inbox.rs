//! The Inbox: open PRs involving any of my accounts, as the search returns them, sorted into
//! status groups per Project.

use serde::{Deserialize, Serialize};

/// One open PR from the Inbox search, with every field the poll query asks for. Field names
/// follow the GraphQL ones, so the cached poll data is this struct as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pr {
    /// GitHub node id; the key everything about this PR hangs off.
    pub id: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub is_draft: bool,
    pub updated_at: String,
    pub viewer_did_author: bool,
    pub repository: RepoRef,
    /// None for a deleted ("ghost") user.
    pub author: Option<Login>,
    pub head_ref_oid: String,
    pub base_ref_name: String,
    pub head_ref_name: String,
    pub is_cross_repository: bool,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    /// MERGEABLE, CONFLICTING or UNKNOWN (not computed yet, e.g. right after a push).
    pub mergeable: String,
    /// APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED, or None when no review rule applies.
    pub review_decision: Option<String>,
    pub status_check_rollup: Option<Rollup>,
    pub review_requests: Nodes<ReviewRequest>,
    pub viewer_latest_review: Option<ViewerReview>,
    pub closing_issues_references: Nodes<ClosingIssue>,
    /// The native Stack this PR is in, if any.
    pub stack: Option<Stack>,
    pub stack_entry: Option<StackEntry>,
    /// Through `associatedPullRequests`: the open PR whose head is this PR's base (a chain parent).
    pub base_ref: Option<BaseRef>,
    /// The account that reached this PR (the first one whose search returned it).
    #[serde(default)]
    pub account: String,
    /// GitHub's `review-requested:@me` search returned it: the request is to the account or to
    /// one of its teams.
    #[serde(default)]
    pub review_requested: bool,
    /// Size chip; set when the Inbox is built, never read from GitHub or the cache.
    #[serde(default, skip_deserializing)]
    pub size: Option<Size>,
    /// The row's review state; None reads "Not reviewed". Set when the Inbox is built.
    #[serde(default, skip_deserializing)]
    pub review: Option<RowReview>,
}

/// What an Inbox row shows of the PR's Runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowReview {
    pub state: RowState,
    /// The queued or running Run (what Cancel and Stop act on), else the Run shown.
    pub run: i64,
    /// From the Review shown, kept while a re-run is queued or running.
    pub impact: Option<String>,
    pub impact_reason: Option<String>,
    pub merge_confidence: Option<i64>,
    /// Open, unresolved must-fix Findings of the Run shown (its Review's manual ones included).
    pub must_fix: u32,
    /// The Run shown ended Incomplete.
    pub incomplete: bool,
    /// The PR's head moved since the Run shown ("Stale — new pushes since this review").
    pub stale: bool,
    /// A Stack child's parent (this number) moved since the Run shown saw it.
    pub stale_parent: Option<u64>,
    /// An automatic queued Run held by the subscription guard: when the 5-hour window resets (Unix seconds).
    pub waiting_until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Queued,
    Running,
    Reviewed,
}

/// Size chip from changed lines (additions + deletions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Size {
    S,
    M,
    L,
}

impl Size {
    pub fn of(changed_lines: u64) -> Size {
        match changed_lines {
            ..100 => Size::S,
            100..500 => Size::M,
            _ => Size::L,
        }
    }

    /// A Section's chip: a Section is one slice of a PR (2–7 per Review), so its cut-offs
    /// sit well below the PR's. S under 40 changed lines, M 40–149, L 150 and up.
    pub fn of_section(changed_lines: u64) -> Size {
        match changed_lines {
            ..40 => Size::S,
            40..150 => Size::M,
            _ => Size::L,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Nodes<T> {
    pub nodes: Vec<T>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoRef {
    /// owner/name
    pub name_with_owner: String,
    /// Asked for the PR's repo only (not an Issue's); None in data polled before it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch_ref: Option<BranchName>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchName {
    pub name: String,
}

/// The Issues `body` closes by keyword ("Fixes #12", "closes: acme/api#3",
/// "Resolves https://github.com/o/r/issues/4"), as (owner/name, number) in order of first
/// mention; a bare `#n` is in `repo`. Mere mentions don't count.
pub fn closing_refs(body: &str, repo: &str) -> Vec<(String, u64)> {
    const KEYWORDS: [&str; 9] = ["close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved"];
    let lower = body.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut out: Vec<(String, u64)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let bounded = start == 0 || !(b[start - 1].is_ascii_alphanumeric() || b[start - 1] == b'_');
        if !bounded || !KEYWORDS.contains(&&lower[start..i]) {
            continue;
        }
        let rest = body[i..].strip_prefix(':').unwrap_or(&body[i..]);
        let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if gap == 0 {
            continue;
        }
        if let Some(r) = issue_ref(&rest[gap..], repo)
            && !out.iter().any(|o| o.0.eq_ignore_ascii_case(&r.0) && o.1 == r.1)
        {
            out.push(r);
        }
    }
    out
}

/// `#n`, `owner/name#n` or an Issue URL at the start of `s`, ending at a word boundary.
fn issue_ref(s: &str, repo: &str) -> Option<(String, u64)> {
    let name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let (repo, digits) = if let Some(path) = s.strip_prefix("https://github.com/") {
        let mut parts = path.splitn(4, '/');
        let (owner, name) = (parts.next()?, parts.next()?);
        (parts.next()? == "issues").then_some(())?;
        (format!("{owner}/{name}"), parts.next()?)
    } else if let Some(n) = s.strip_prefix('#') {
        (repo.to_owned(), n)
    } else {
        let (name, n) = s.split_once('#')?;
        let (owner, short) = name.split_once('/')?;
        (owner.chars().all(name_char) && short.chars().all(name_char)).then_some(())?;
        (name.to_owned(), n)
    };
    let (owner, name) = repo.split_once('/')?;
    // The repo goes into a GraphQL query: only plain owner/name characters.
    if owner.is_empty() || name.is_empty() || !owner.chars().chain(name.chars()).all(name_char) {
        return None;
    }
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    if end == 0 || digits[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some((repo, digits[..end].parse().ok()?))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    pub login: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rollup {
    /// EXPECTED, ERROR, FAILURE, PENDING or SUCCESS.
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequest {
    pub requested_reviewer: Option<Reviewer>,
}

/// A requested User (`login`) or Team (`slug`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reviewer {
    #[serde(rename = "__typename")]
    pub typename: String,
    pub login: Option<String>,
    pub slug: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerReview {
    /// PENDING, COMMENTED, APPROVED, CHANGES_REQUESTED or DISMISSED.
    pub state: String,
    pub submitted_at: Option<String>,
    pub commit: Option<Oid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Oid {
    pub oid: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosingIssue {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub repository: RepoRef,
    pub labels: Nodes<Label>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stack {
    pub number: u64,
    pub size: u64,
    pub base_ref_name: String,
    pub entries: Nodes<StackMember>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackMember {
    pub position: u64,
    pub pull_request: StackPr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackPr {
    pub id: String,
    pub number: u64,
    pub state: String,
    pub is_draft: bool,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub head_ref_oid: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StackEntry {
    pub position: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseRef {
    pub associated_pull_requests: Nodes<ParentPr>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParentPr {
    pub id: String,
    pub number: u64,
    pub url: String,
    pub head_ref_oid: String,
}

impl Pr {
    fn reviewers(&self) -> impl Iterator<Item = &Reviewer> {
        self.review_requests.nodes.iter().filter_map(|r| r.requested_reviewer.as_ref())
    }

    /// A review is requested from the account itself, not only from one of its teams.
    pub fn asked_by_name(&self) -> bool {
        self.reviewers().any(|r| r.login.as_deref() == Some(self.account.as_str()))
    }
}

/// Status groups, declared in the order the Inbox shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NeedsMyReview,
    MineChangesRequested,
    MineReadyToMerge,
    MineWaiting,
    MineDrafts,
    /// Reviewed by me, waiting on the author.
    ReviewedByMe,
    /// Shown collapsed.
    OtherInvolvement,
}

impl Status {
    /// Where `pr` goes for the account that reached it.
    pub fn of(pr: &Pr) -> Status {
        // A Team request carries a slug and no login: it is mine when GitHub's search says so.
        let requested = pr.asked_by_name() || (pr.review_requested && pr.reviewers().any(|r| r.typename == "Team"));
        let failing = pr.status_check_rollup.as_ref().is_some_and(|r| matches!(r.state.as_str(), "FAILURE" | "ERROR"));
        let reviewed = pr.viewer_latest_review.as_ref().is_some_and(|r| r.state != "PENDING");
        match pr.review_decision.as_deref() {
            _ if pr.viewer_did_author && pr.is_draft => Status::MineDrafts,
            Some("CHANGES_REQUESTED") if pr.viewer_did_author => Status::MineChangesRequested,
            Some("APPROVED") if pr.viewer_did_author && !failing && pr.mergeable != "CONFLICTING" => {
                Status::MineReadyToMerge
            }
            _ if pr.viewer_did_author => Status::MineWaiting,
            _ if requested => Status::NeedsMyReview,
            _ if reviewed => Status::ReviewedByMe,
            _ => Status::OtherInvolvement,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub status: Status,
    /// Most recently updated Stack first, each Stack parent before child.
    pub prs: Vec<Pr>,
    /// What to draw, in order: each of `prs` once, indented under its parent, plus ghost parents.
    pub rows: Vec<Row>,
}

/// One drawn line of a Group.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// 0 for a Stack's root (or a PR outside any Stack).
    pub depth: usize,
    /// The PR's node id; for a real row, the id of one of the Group's `prs`.
    pub id: String,
    /// Set when the PR is a parent outside the Inbox.
    pub ghost: Option<Ghost>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ghost {
    pub number: u64,
    pub url: String,
}

/// One sidebar entry: a Project, or "No Project" (`id` None), with its non-empty groups.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InboxProject {
    pub id: Option<i64>,
    pub name: String,
    /// PRs in Needs my review.
    pub needs_review: usize,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inbox {
    /// When the shown data was polled (RFC 3339, UTC); None before the first poll.
    pub polled_at: Option<String>,
    /// Projects by name, then "No Project" last.
    pub projects: Vec<InboxProject>,
    /// The entry to show: the last one selected, while it still exists.
    pub selected: Option<i64>,
    /// Minutes between polls while the window is open.
    pub poll_minutes: u32,
    /// Why some accounts' PRs are older than `polled_at`: set by a poll in which their search failed.
    pub poll_error: Option<String>,
}

/// The open native Stack entry right below `position`, if any.
fn below(stack: &Stack, position: u64) -> Option<&StackMember> {
    let open = stack.entries.nodes.iter().filter(|e| e.position < position && e.pull_request.state == "OPEN");
    open.max_by_key(|e| e.position)
}

/// The parent of `pr`, as (id, ghost data in case it isn't in the Inbox, its head SHA): from
/// its native Stack when it has one, else from a same-repo chain.
pub(crate) fn parent(pr: &Pr) -> Option<(String, Ghost, &str)> {
    if let (Some(stack), Some(entry)) = (&pr.stack, &pr.stack_entry) {
        let p = &below(stack, entry.position)?.pull_request;
        return Some((p.id.clone(), Ghost { number: p.number, url: p.url.clone() }, &p.head_ref_oid));
    }
    let chain = pr.base_ref.as_ref()?.associated_pull_requests.nodes.first()?;
    if pr.is_cross_repository || chain.id == pr.id {
        return None;
    }
    Some((chain.id.clone(), Ghost { number: chain.number, url: chain.url.clone() }, &chain.head_ref_oid))
}

/// A PR next to another in its Stack, for the workspace's Stack line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StackLink {
    pub number: u64,
    pub url: String,
    /// The PR when it is in the Inbox (it opens in the app); None opens `url` on GitHub.
    pub pr: Option<Pr>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StackLine {
    pub parent: Option<StackLink>,
    /// Lowest PR number first.
    pub children: Vec<StackLink>,
}

/// Where Inbox PR `id` sits in its Stack, from the same data the Inbox tree uses.
pub fn stack_line(prs: &[Pr], id: &str) -> Option<StackLine> {
    let me = prs.iter().find(|p| p.id == id)?;
    let link = |id: &str, number: u64, url: &str| StackLink {
        number,
        url: url.to_owned(),
        pr: prs.iter().find(|p| p.id == id).cloned(),
    };
    let up = parent(me).map(|(id, g, _)| link(&id, g.number, &g.url));
    let mut children: Vec<StackLink> = prs
        .iter()
        .filter(|p| parent(p).is_some_and(|(up, ..)| up == me.id))
        .map(|p| link(&p.id, p.number, &p.url))
        .collect();
    // The native Stack also knows the child when it isn't in the Inbox.
    if let (Some(stack), Some(entry)) = (&me.stack, &me.stack_entry) {
        let above = stack.entries.nodes.iter().filter(|e| e.position > entry.position && e.pull_request.state == "OPEN");
        if let Some(p) = above.min_by_key(|e| e.position).map(|e| &e.pull_request)
            && !children.iter().any(|c| c.url == p.url)
        {
            children.push(link(&p.id, p.number, &p.url));
        }
    }
    children.sort_by_key(|c| c.number);
    Some(StackLine { parent: up, children })
}

/// Sorts `prs` into the non-empty groups, in the fixed order. Each Stack goes whole into the
/// group of its most urgent member.
pub fn group(prs: Vec<Pr>) -> Vec<Group> {
    use std::collections::{HashMap, HashSet};
    let ids: HashSet<String> = prs.iter().map(|p| p.id.clone()).collect();
    // Every node of every Stack: Inbox PRs and the ghost parents above them.
    let mut parents: HashMap<String, Option<String>> = HashMap::new();
    let mut ghosts: HashMap<String, Ghost> = HashMap::new();
    for pr in &prs {
        let up = parent(pr);
        if let Some((id, ghost, _)) = &up
            && !ids.contains(id)
        {
            ghosts.insert(id.clone(), ghost.clone());
            parents.entry(id.clone()).or_insert(None);
        }
        // Ghosts further down a native Stack sit on each other, as the Stack orders them.
        if let (Some(stack), Some(entry)) = (&pr.stack, &pr.stack_entry) {
            let mut at = below(stack, entry.position);
            while let Some(e) = at.filter(|e| !ids.contains(&e.pull_request.id)) {
                at = below(stack, e.position);
                let p = &e.pull_request;
                ghosts.insert(p.id.clone(), Ghost { number: p.number, url: p.url.clone() });
                parents.insert(p.id.clone(), at.map(|a| a.pull_request.id.clone()));
            }
        }
        parents.insert(pr.id.clone(), up.map(|u| u.0));
    }
    let root = |id: &String| {
        let mut id = id.clone();
        let mut seen = HashSet::new();
        while let Some(Some(up)) = parents.get(&id) {
            if !seen.insert(id.clone()) {
                break; // a cycle; GitHub should never return one
            }
            id = up.clone();
        }
        id
    };
    let mut children: HashMap<&String, Vec<&String>> = HashMap::new();
    for (id, up) in &parents {
        if let Some(up) = up {
            children.entry(up).or_default().push(id);
        }
    }
    let by_id: HashMap<&String, &Pr> = prs.iter().map(|p| (&p.id, p)).collect();
    let number = |id: &String| by_id.get(id).map_or_else(|| ghosts[id].number, |p| p.number);
    for kids in children.values_mut() {
        kids.sort_by_key(|id| number(id));
    }

    // One tree per root, drawn parent before child.
    let roots: HashSet<String> = prs.iter().map(|p| root(&p.id)).collect();
    let mut drawn = HashSet::new();
    let mut stacks: Vec<(Status, &String, &String, Vec<Row>)> = roots
        .iter()
        .map(|r| {
            let mut rows = Vec::new();
            let mut todo = vec![(0, r)];
            while let Some((depth, id)) = todo.pop() {
                if drawn.insert(id) {
                    rows.push(Row { depth, id: id.clone(), ghost: ghosts.get(id).cloned() });
                    todo.extend(children.get(id).into_iter().flatten().rev().map(|kid| (depth + 1, *kid)));
                }
            }
            let members = rows.iter().filter_map(|r| by_id.get(&r.id));
            let status = members.clone().map(|p| Status::of(p)).min().unwrap();
            let updated = members.map(|p| &p.updated_at).max().unwrap();
            (status, updated, r, rows)
        })
        .collect();
    // Most urgent group first; within it, most recently updated Stack first.
    stacks.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(a.1)).then_with(|| a.2.cmp(b.2)));

    let mut groups: Vec<Group> = Vec::new();
    for (status, _, _, rows) in stacks {
        if groups.last().is_none_or(|g| g.status != status) {
            groups.push(Group { status, prs: Vec::new(), rows: Vec::new() });
        }
        let g = groups.last_mut().unwrap();
        g.prs.extend(rows.iter().filter_map(|r| by_id.get(&r.id).map(|p| (*p).clone())));
        g.rows.extend(rows);
    }
    groups
}
