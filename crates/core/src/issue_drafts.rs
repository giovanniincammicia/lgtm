//! Create issue from a Finding: the stored draft the preview shows and edits, and the Issue
//! badge a created Issue leaves. The GitHub call itself is made by `App::create_issue`, only
//! from a stored draft.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::review::{self, Finding, IssueBadge};

/// The preview: exactly what GitHub would receive.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueDraft {
    pub id: i64,
    pub finding: i64,
    /// The account that creates it (the Project's).
    pub account: String,
    /// owner/name: the PR's repo.
    pub repo: String,
    pub title: String,
    pub body: String,
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The PR node id Finding `finding` belongs to.
pub fn pr_of_finding(conn: &Connection, finding: i64) -> Result<String, String> {
    conn.query_row(
        "SELECT pr_id FROM reviews JOIN findings f ON f.review_id = reviews.id WHERE f.id = ?1",
        [finding],
        |r| r.get(0),
    )
    .optional()
    .map_err(err)?
    .ok_or_else(|| format!("There is no Finding {finding}."))
}

/// The Finding draft `id` is for.
pub fn finding_of(conn: &Connection, id: i64) -> Result<i64, String> {
    conn.query_row("SELECT finding_id FROM issue_drafts WHERE id = ?1", [id], |r| r.get(0))
        .optional()
        .map_err(err)?
        .ok_or_else(|| format!("There is no Issue draft {id}; open the preview again."))
}

/// Finding `finding`'s Issue draft, made on first use, from the Finding as shown now.
pub fn draft(conn: &Connection, finding: i64, account: &str, repo: &str, pr_url: &str) -> Result<IssueDraft, String> {
    let pr = pr_of_finding(conn, finding)?;
    let review = review::load(conn, &pr)?.ok_or("This PR has no Review.")?;
    let f = review.findings.iter().find(|f| f.id == finding).ok_or("This Finding is not in the Review shown now.")?;
    let commit = match f.anchor.side.as_deref() {
        Some("old") => review.run.base_sha.clone(),
        _ => review.run.head_sha.clone(),
    }
    .ok_or("The Review has no commit to link to.")?;
    conn.execute("INSERT OR IGNORE INTO issue_drafts (finding_id) VALUES (?1)", [finding]).map_err(err)?;
    let (id, title, body): (i64, Option<String>, Option<String>) = conn
        .query_row("SELECT id, title, body FROM issue_drafts WHERE finding_id = ?1", [finding], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(err)?;
    Ok(IssueDraft {
        id,
        finding,
        account: account.into(),
        repo: repo.into(),
        title: title.unwrap_or_else(|| f.title.clone()),
        body: body.unwrap_or_else(|| default_body(f, repo, &commit, pr_url)),
    })
}

/// Why it was flagged, a permalink at the reviewed commit, and the PR it was found in.
fn default_body(f: &Finding, repo: &str, commit: &str, pr_url: &str) -> String {
    let lines = match (f.anchor.start_line, f.anchor.end_line) {
        (Some(s), Some(e)) if s == e => format!("#L{s}"),
        (Some(s), Some(e)) => format!("#L{s}-L{e}"),
        _ => String::new(),
    };
    let permalink = format!("https://github.com/{repo}/blob/{commit}/{}{lines}", f.anchor.file);
    format!("{}\n\n{permalink}\n\nFlagged while reviewing {pr_url}", f.why)
}

/// Stores the preview as the user left it.
pub fn save(conn: &Connection, id: i64, title: &str, body: &str) -> Result<(), String> {
    finding_of(conn, id)?;
    conn.execute("UPDATE issue_drafts SET title = ?2, body = ?3 WHERE id = ?1", params![id, title, body]).map_err(err)?;
    Ok(())
}

/// Refuses what should not reach GitHub, before GitHub is asked anything.
pub fn check(conn: &Connection, d: &IssueDraft) -> Result<(), String> {
    if d.title.trim().is_empty() {
        return Err("Write a title: GitHub needs one to create an Issue.".into());
    }
    match issue_number(conn, d.finding)? {
        Some(n) => Err(format!("This Finding already has Issue #{n}.")),
        None => Ok(()),
    }
}

/// The number of the Issue created from Finding `finding`, if any.
pub fn issue_number(conn: &Connection, finding: i64) -> Result<Option<i64>, String> {
    conn.query_row("SELECT issue_number FROM findings WHERE id = ?1", [finding], |r| r.get(0))
        .optional()
        .map_err(err)?
        .ok_or_else(|| format!("There is no Finding {finding}."))
}

/// After GitHub created the Issue: the Finding's Issue badge, and the draft is gone.
pub fn created(conn: &mut Connection, d: &IssueDraft, issue: &IssueBadge) -> Result<(), String> {
    let tx = conn.transaction().map_err(err)?;
    tx.execute(
        "UPDATE findings SET issue_number = ?2, issue_id = ?3, issue_url = ?4 WHERE id = ?1",
        params![d.finding, issue.number, issue.id, issue.url],
    )
    .map_err(err)?;
    tx.execute("DELETE FROM issue_drafts WHERE id = ?1", [d.id]).map_err(err)?;
    tx.commit().map_err(err)
}
