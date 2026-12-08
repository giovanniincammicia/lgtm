//! Posting a Review: the stored draft the preview shows and edits, and what a post leaves
//! behind (Posted badges). The GitHub calls themselves are made by `App::post_review`, only
//! from a stored draft.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::review::{self, Finding, Review};

const VERDICTS: &[&str] = &["COMMENT", "APPROVE", "REQUEST_CHANGES"];

/// The preview: exactly what GitHub would receive, plus what the user decides on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PostDraft {
    pub id: i64,
    /// The account that posts (the Project's).
    pub account: String,
    /// The reviewed commit the review is pinned to.
    pub commit: String,
    /// The PR is the posting account's own: only COMMENT is allowed.
    pub own_pr: bool,
    /// COMMENT, APPROVE or REQUEST_CHANGES.
    pub verdict: String,
    /// The user's own words; never the AI summary.
    pub body: String,
    /// Every open, non-Ignored, unposted, unresolved Finding.
    pub comments: Vec<DraftComment>,
    /// The PR's head is no longer the reviewed commit.
    pub head_moved: bool,
    /// Commits pushed since the reviewed one, when GitHub could count them.
    pub new_commits: Option<u64>,
    /// A pending review a failed post of this draft left on GitHub: the only one
    /// "Delete pending review" may delete.
    pub pending_review: Option<String>,
}

/// One checklist line: the inline (or, without a line, file-level) comment a Finding becomes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DraftComment {
    pub finding: i64,
    pub title: String,
    pub path: String,
    /// LEFT (the base's lines) or RIGHT (the PR's); None for a file-level comment.
    pub side: Option<String>,
    /// Set for a range of more than one line.
    pub start_line: Option<i64>,
    /// None for a file-level comment.
    pub line: Option<i64>,
    /// What GitHub receives as the comment.
    pub text: String,
    pub ticked: bool,
}

/// The preview as the user left it.
#[derive(Debug, Clone, Deserialize)]
pub struct DraftEdit {
    pub verdict: String,
    pub body: String,
    /// (Finding id, comment text, ticked).
    pub comments: Vec<(i64, String, bool)>,
}

/// The user's change to one checklist line.
#[derive(Serialize, Deserialize)]
struct Stored {
    /// None: the text made from the Finding.
    text: Option<String>,
    ticked: bool,
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The Finding as a comment. Proposed code is a one-click suggestion only when the anchored
/// new-side lines all sit inside one of the Review's Changes (lines the PR added, so GitHub
/// can apply it over exactly them); anywhere else it is a plain code block.
fn default_text(f: &Finding, review: &Review) -> String {
    let text = format!("**{}**\n\n{}\n\n{}", f.title, label(f), f.why);
    let Some(code) = &f.proposed_code else { return text };
    let a = &f.anchor;
    let lines = match (a.side.as_deref(), a.end_line) {
        (Some("new"), Some(end)) => {
            let start = a.start_line.unwrap_or(end);
            let mut changes = review.sections.iter().flat_map(|s| &s.changes).chain(&review.unexplained);
            changes.any(|c| c.file == a.file && c.new_start <= start && end < c.new_start + c.additions)
        }
        _ => false,
    };
    let fence = if code.contains("```") { "````" } else { "```" };
    format!("{text}\n\n{fence}{}\n{}\n{fence}", if lines { "suggestion" } else { "" }, code.trim_end_matches('\n'))
}

/// Whether every line of `a` sits in a hunk of the Review's diff (its Changes plus the 3 lines
/// of context git and GitHub show around each), the only lines GitHub takes an inline comment on.
fn in_diff(a: &review::Anchor, review: &Review) -> bool {
    let (Some(side), Some(end)) = (a.side.as_deref(), a.end_line) else { return false };
    let changes: Vec<_> = review.sections.iter().flat_map(|s| &s.changes).chain(&review.unexplained).filter(|c| c.file == a.file).collect();
    (a.start_line.unwrap_or(end)..=end).all(|l| {
        changes.iter().any(|c| {
            let (first, n) = if side == "old" { (c.old_start, c.deletions) } else { (c.new_start, c.additions) };
            first - 3 <= l && l < first + n + 3
        })
    })
}

/// "_Must fix · 90% confidence_": how sure and how serious, under a Finding's title.
fn label(f: &Finding) -> String {
    let kind = match f.severity.as_deref() {
        Some("must_fix") => "Must fix",
        Some(_) => "Should fix",
        None => "Improvement",
    };
    format!("_{kind} · {}% confidence_", (f.confidence * 100.0).round())
}

/// `pr`'s Review as shown now, and the commit a post about it is made against.
fn to_post(conn: &Connection, pr: &str) -> Result<(Review, String), String> {
    let review = review::load(conn, pr)?.ok_or("This PR has no Review to post.")?;
    let commit = review.run.head_sha.clone().ok_or("The Review has no commit to post against.")?;
    Ok((review, commit))
}

/// The PR node id of draft `id`.
pub fn pr_of(conn: &Connection, id: i64) -> Result<String, String> {
    conn.query_row(
        "SELECT pr_id FROM reviews JOIN post_drafts d ON d.review_id = reviews.id WHERE d.id = ?1",
        [id],
        |r| r.get(0),
    )
    .optional()
    .map_err(err)?
    .ok_or_else(|| format!("There is no draft {id}; open the preview again."))
}

/// `pr`'s review draft, made on first use, against its Review as shown now.
pub fn draft(conn: &Connection, pr: &str, account: &str, own_pr: bool) -> Result<PostDraft, String> {
    let (review, commit) = to_post(conn, pr)?;
    conn.execute("INSERT OR IGNORE INTO post_drafts (review_id) SELECT id FROM reviews WHERE pr_id = ?1", [pr])
        .map_err(err)?;
    let (id, verdict, body, stored, pending_review): (i64, Option<String>, String, String, Option<String>) = conn
        .query_row(
            "SELECT d.id, verdict, body, comments, pending_review_id FROM post_drafts d
             JOIN reviews ON reviews.id = d.review_id WHERE reviews.pr_id = ?1 AND kind = 'review'",
            [pr],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(err)?;
    let stored: HashMap<String, Stored> = serde_json::from_str(&stored).unwrap_or_default();
    let postable = |f: &&Finding| f.state == "open" && !f.resolved && f.posted.is_none();
    let findings: Vec<&Finding> = review.findings.iter().filter(postable).collect();
    let comments = findings
        .iter()
        .map(|f| {
            // A line anchor needs a side, an end line and lines GitHub shows; anything less is the whole file.
            let line = f.anchor.side.as_ref().and(f.anchor.end_line).filter(|_| in_diff(&f.anchor, &review));
            let start = f.anchor.start_line.filter(|s| line.is_some_and(|l| l != *s));
            let s = stored.get(&f.id.to_string());
            DraftComment {
                finding: f.id,
                title: f.title.clone(),
                path: f.anchor.file.clone(),
                side: line.map(|_| if f.anchor.side.as_deref() == Some("old") { "LEFT" } else { "RIGHT" }.into()),
                start_line: start,
                line,
                text: s.and_then(|s| s.text.clone()).unwrap_or_else(|| {
                    let text = default_text(f, &review);
                    match (line, f.anchor.side.as_ref(), f.anchor.end_line) {
                        // A line anchor GitHub can't place says which lines it means.
                        (None, Some(side), Some(end)) => match f.anchor.start_line.filter(|s| *s != end) {
                            Some(start) => format!("_{side} lines {start}–{end}_\n\n{text}"),
                            None => format!("_{side} line {end}_\n\n{text}"),
                        },
                        _ => text,
                    }
                }),
                ticked: s.is_none_or(|s| s.ticked),
            }
        })
        .collect();
    let must_fix = findings.iter().any(|f| f.severity.as_deref() == Some("must_fix"));
    let preset = if must_fix { "REQUEST_CHANGES" } else { "COMMENT" };
    let verdict = if own_pr { "COMMENT".into() } else { verdict.unwrap_or_else(|| preset.into()) };
    Ok(PostDraft {
        id,
        account: account.into(),
        commit,
        own_pr,
        verdict,
        body,
        comments,
        head_moved: false,
        new_commits: None,
        pending_review,
    })
}

/// Stores the preview as the user left it.
pub fn save(conn: &Connection, id: i64, e: &DraftEdit, own_pr: bool) -> Result<(), String> {
    if !VERDICTS.contains(&e.verdict.as_str()) {
        return Err(format!("{:?} is not a verdict: COMMENT, APPROVE or REQUEST_CHANGES.", e.verdict));
    }
    if own_pr && e.verdict != "COMMENT" {
        return Err("On your own PR you can only comment.".into());
    }
    let defaults: HashMap<i64, String> = {
        let pr = pr_of(conn, id)?;
        let review = review::load(conn, &pr)?.ok_or("This PR has no Review to post.")?;
        review.findings.iter().map(|f| (f.id, default_text(f, &review))).collect()
    };
    let mut stored = HashMap::new();
    for (finding, text, ticked) in &e.comments {
        let default = defaults.get(finding).ok_or_else(|| format!("Finding {finding} is not in this Review."))?;
        let text = (text != default).then(|| text.clone());
        stored.insert(finding.to_string(), Stored { text, ticked: *ticked });
    }
    let stored = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE post_drafts SET verdict = ?2, body = ?3, comments = ?4 WHERE id = ?1",
        params![id, e.verdict, e.body, stored],
    )
    .map_err(err)?;
    Ok(())
}

/// Refuses what GitHub would reject, before GitHub is asked anything.
pub fn check(d: &PostDraft) -> Result<(), String> {
    if d.own_pr && d.verdict != "COMMENT" {
        return Err("On your own PR you can only comment.".into());
    }
    // The ticked comments carry the review; a body is needed only when there are none.
    if d.verdict != "APPROVE" && d.body.trim().is_empty() && !d.comments.iter().any(|c| c.ticked) {
        return Err("Write a body or tick a comment: GitHub needs one to comment or request changes.".into());
    }
    if d.comments.iter().any(|c| c.ticked && c.text.trim().is_empty()) {
        return Err("A ticked comment is empty; write it or untick it.".into());
    }
    Ok(())
}

/// The inline threads of `d`'s ticked line comments, as `addPullRequestReview` takes them.
pub fn threads(d: &PostDraft) -> Vec<Value> {
    d.comments
        .iter()
        .filter(|c| c.ticked && c.line.is_some())
        .map(|c| {
            let mut t = json!({ "path": c.path, "side": c.side, "line": c.line, "body": c.text });
            if let Some(start) = c.start_line {
                t["startLine"] = json!(start);
                t["startSide"] = json!(c.side);
            }
            t
        })
        .collect()
}

/// Records the review GitHub created for draft `id` and has not submitted yet.
pub fn set_pending(conn: &Connection, id: i64, review: Option<&str>) -> Result<(), String> {
    conn.execute("UPDATE post_drafts SET pending_review_id = ?2 WHERE id = ?1", params![id, review]).map_err(err)?;
    Ok(())
}

/// The ticked file-level comments of `d`: one `addPullRequestReviewThread` each.
pub fn file_comments(d: &PostDraft) -> impl Iterator<Item = &DraftComment> {
    d.comments.iter().filter(|c| c.ticked && c.line.is_none())
}

/// After a submitted review: badges on the posted Findings (each its own comment, given in
/// ticked order, else the review when GitHub's comment is unknown), and the draft is gone.
pub fn posted(conn: &mut Connection, d: &PostDraft, review: (&str, &str), comments: &[Value]) -> Result<(), String> {
    let ticked: Vec<&DraftComment> = d.comments.iter().filter(|c| c.ticked).collect();
    let tx = conn.transaction().map_err(err)?;
    for (i, c) in ticked.iter().enumerate() {
        let gh = comments.get(i);
        let s = |k: &str| gh.and_then(|g| g[k].as_str()).map(str::to_owned);
        let (id, url) = (s("id").unwrap_or_else(|| review.0.to_owned()), s("url").unwrap_or_else(|| review.1.to_owned()));
        tx.execute(
            "UPDATE findings SET posted_kind = 'review_comment', posted_id = ?2, posted_url = ?3, posted_commit = ?4
             WHERE id = ?1",
            params![c.finding, id, url, d.commit],
        )
        .map_err(err)?;
    }
    tx.execute("DELETE FROM post_drafts WHERE id = ?1", [d.id]).map_err(err)?;
    tx.commit().map_err(err)
}

/// Clears Finding `id`'s Posted badge: it can be posted again.
pub fn remove_badge(conn: &Connection, id: i64) -> Result<(), String> {
    let rows = conn
        .execute(
            "UPDATE findings SET posted_kind = NULL, posted_id = NULL, posted_url = NULL, posted_commit = NULL WHERE id = ?1",
            [id],
        )
        .map_err(err)?;
    if rows == 0 {
        return Err(format!("There is no Finding {id}."));
    }
    Ok(())
}

/// Finding `f` as Markdown: title, a file:line link at the reviewed commit, why it was
/// flagged and the proposed code.
fn finding_markdown(f: &Finding, repo: &str, run: &review::Run) -> String {
    let a = &f.anchor;
    // Old-side lines live in the base commit.
    let commit = if a.side.as_deref() == Some("old") { &run.base_sha } else { &run.head_sha };
    let url = format!("https://github.com/{repo}/blob/{}/{}", commit.as_deref().unwrap_or_default(), a.file);
    let (label, url) = match (a.side.is_some(), a.start_line, a.end_line) {
        (true, Some(s), Some(e)) if s != e => (format!("{}:{s}-{e}", a.file), format!("{url}#L{s}-L{e}")),
        (true, Some(s), _) => (format!("{}:{s}", a.file), format!("{url}#L{s}")),
        _ => (a.file.clone(), url),
    };
    let mut md = format!("### {}\n\n{} · [{label}]({url})\n\n{}\n", f.title, self::label(f), f.why);
    if let Some(code) = f.proposed_code.as_deref().filter(|c| !c.trim().is_empty()) {
        let mut fence = "```".to_owned();
        while code.contains(&fence) {
            fence.push('`');
        }
        md += &format!("\n{fence}\n{}\n{fence}\n", code.trim_end_matches('\n'));
    }
    md
}

/// The summary, then each of `findings`, as Markdown.
fn review_markdown(summary: Option<&str>, findings: &[&Finding], repo: &str, run: &review::Run) -> String {
    let summary = summary.filter(|s| !s.trim().is_empty()).map(|s| format!("{}\n", s.trim_end()));
    let parts = summary.into_iter().chain(findings.iter().map(|f| finding_markdown(f, repo, run)));
    parts.collect::<Vec<_>>().join("\n")
}

/// "Copy Markdown": `pr`'s Review (summary and every open, unresolved Finding), or just
/// Finding `finding`.
pub fn markdown(conn: &Connection, pr: &str, repo: &str, finding: Option<i64>) -> Result<String, String> {
    let review = review::load(conn, pr)?.ok_or("This PR has no Review.")?;
    let run = &review.run;
    if let Some(id) = finding {
        let f = review.findings.iter().find(|f| f.id == id).ok_or_else(|| format!("Finding {id} is not in this Review."))?;
        return Ok(finding_markdown(f, repo, run));
    }
    let open: Vec<&Finding> =
        review.findings.iter().filter(|f| f.state == "open" && !f.resolved).collect();
    Ok(review_markdown(run.summary.as_deref(), &open, repo, run))
}

/// The "Post as comment" preview: one PR conversation comment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommentDraft {
    pub id: i64,
    /// The account that posts (the Project's).
    pub account: String,
    /// The reviewed commit its links point at.
    pub commit: String,
    /// Exactly what GitHub receives.
    pub body: String,
    /// The Findings it covers: they get the Posted badge.
    pub findings: Vec<i64>,
}

/// A `pr_comment` draft's `comments` column: what it covers, and the user's text.
#[derive(Serialize, Deserialize, PartialEq, Default)]
struct CommentScope {
    /// One Finding (from its card), else the whole Review.
    finding: Option<i64>,
    /// None: the Markdown made from the Review.
    body: Option<String>,
}

/// `pr`'s comment draft covering Finding `finding`, else the whole Review (summary and every
/// open, non-Ignored, unposted, unresolved Finding). Each scope keeps its own
/// draft, so switching scope loses no edit.
pub fn comment_draft(
    conn: &Connection,
    pr: &str,
    repo: &str,
    account: &str,
    finding: Option<i64>,
) -> Result<CommentDraft, String> {
    let (review, commit) = to_post(conn, pr)?;
    let (findings, summary): (Vec<&Finding>, _) = match finding {
        Some(id) => {
            let f =
                review.findings.iter().find(|f| f.id == id).ok_or_else(|| format!("Finding {id} is not in this Review."))?;
            if f.posted.is_some() {
                return Err("This Finding is already posted; remove its badge to post it again.".into());
            }
            (vec![f], None)
        }
        None => {
            let postable = |f: &&Finding| f.state == "open" && !f.resolved && f.posted.is_none();
            (review.findings.iter().filter(postable).collect(), review.run.summary.as_deref())
        }
    };
    let key = finding.map(|f| f.to_string()).unwrap_or_default();
    let fresh = serde_json::to_string(&CommentScope { finding, body: None }).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO post_drafts (review_id, kind, scope, comments)
         SELECT id, 'pr_comment', ?2, ?3 FROM reviews WHERE pr_id = ?1",
        params![pr, key, fresh],
    )
    .map_err(err)?;
    let (id, stored): (i64, String) = conn
        .query_row(
            "SELECT d.id, comments FROM post_drafts d JOIN reviews ON reviews.id = d.review_id
             WHERE reviews.pr_id = ?1 AND kind = 'pr_comment' AND scope = ?2",
            params![pr, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    let body = serde_json::from_str::<CommentScope>(&stored).unwrap_or_default().body;
    Ok(CommentDraft {
        id,
        account: account.into(),
        commit,
        body: body.unwrap_or_else(|| review_markdown(summary, &findings, repo, &review.run)),
        findings: findings.iter().map(|f| f.id).collect(),
    })
}

/// The PR node id and the scope of comment draft `id`.
pub fn comment_of(conn: &Connection, id: i64) -> Result<(String, Option<i64>), String> {
    let (pr, stored): (String, String) = conn
        .query_row(
            "SELECT pr_id, comments FROM reviews JOIN post_drafts d ON d.review_id = reviews.id
             WHERE d.id = ?1 AND kind = 'pr_comment'",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)?
        .ok_or_else(|| format!("There is no comment draft {id}; open the preview again."))?;
    let scope: CommentScope = serde_json::from_str(&stored).unwrap_or_default();
    Ok((pr, scope.finding))
}

/// Stores the comment's text as the user left it.
pub fn save_comment(conn: &Connection, id: i64, body: &str) -> Result<(), String> {
    let (_, finding) = comment_of(conn, id)?;
    let scope = serde_json::to_string(&CommentScope { finding, body: Some(body.into()) }).map_err(|e| e.to_string())?;
    conn.execute("UPDATE post_drafts SET comments = ?2 WHERE id = ?1", params![id, scope]).map_err(err)?;
    Ok(())
}

/// After a posted comment: its Findings get the Posted badge, and the draft is gone.
pub fn commented(conn: &mut Connection, d: &CommentDraft, comment: (&str, &str)) -> Result<(), String> {
    let tx = conn.transaction().map_err(err)?;
    for f in &d.findings {
        tx.execute(
            "UPDATE findings SET posted_kind = 'pr_comment', posted_id = ?2, posted_url = ?3, posted_commit = ?4
             WHERE id = ?1",
            params![f, comment.0, comment.1, d.commit],
        )
        .map_err(err)?;
    }
    tx.execute("DELETE FROM post_drafts WHERE id = ?1", [d.id]).map_err(err)?;
    tx.commit().map_err(err)
}
