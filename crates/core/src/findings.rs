//! What the user does to a Finding from the Findings panel: Ignore it, edit it, add a manual one.

use rusqlite::{Connection, params};
use serde::Deserialize;

use crate::review::{self, Anchor, CATEGORIES};

/// The parts of a Finding the user may rewrite.
#[derive(Debug, Clone, Deserialize)]
pub struct FindingEdit {
    /// `problem` or `improvement`.
    pub kind: String,
    /// `must_fix` or `should_fix` for a problem; None for an improvement.
    pub severity: Option<String>,
    pub title: String,
    pub why: String,
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

fn found(id: i64, rows: usize) -> Result<(), String> {
    if rows == 0 {
        return Err(format!("There is no Finding {id}."));
    }
    Ok(())
}

/// Sets the Finding state (`open` or `ignored`) of Finding `id`, with the Ignore reason if any.
pub fn set_state(conn: &Connection, id: i64, state: &str, reason: Option<&str>) -> Result<(), String> {
    let rows = conn
        .execute("UPDATE findings SET state = ?2, ignore_reason = ?3 WHERE id = ?1", params![id, state, reason])
        .map_err(err)?;
    found(id, rows)
}

/// Checks an edit: a known kind, a severity exactly when it is a problem, a title and a why.
pub fn check(e: &FindingEdit) -> Result<(), String> {
    match (e.kind.as_str(), e.severity.as_deref()) {
        ("problem", Some("must_fix" | "should_fix")) | ("improvement", None) => {}
        ("problem", _) => return Err("A problem needs a severity: Must fix or Should fix.".into()),
        ("improvement", _) => return Err("An improvement has no severity.".into()),
        (k, _) => return Err(format!("{k:?} is not a Finding kind: problem or improvement.")),
    }
    if e.title.trim().is_empty() || e.why.trim().is_empty() {
        return Err("A Finding needs a title and a why.".into());
    }
    Ok(())
}

/// A Finding the user writes: never sent to, matched or changed by a Run.
#[derive(Debug, Clone, Deserialize)]
pub struct NewFinding {
    #[serde(flatten)]
    pub edit: FindingEdit,
    /// One of `review::CATEGORIES`.
    pub category: String,
    pub anchor: Anchor,
}

/// Adds a manual Finding to `pr`'s Review, on a file its diff changes. Returns its id.
pub fn add(conn: &Connection, pr: &str, f: &NewFinding) -> Result<i64, String> {
    check_new(conn, pr, f)?;
    let (e, a) = (&f.edit, &f.anchor);
    conn.execute(
        "INSERT INTO findings (review_id, run_id, kind, severity, category, confidence, title, why, evidence,
                               file, side, start_line, end_line, manual)
         VALUES ((SELECT id FROM reviews WHERE pr_id = ?1), NULL, ?2, ?3, ?4, 1.0, ?5, ?6, '', ?7, ?8, ?9, ?10, 1)",
        params![pr, e.kind, e.severity, f.category, e.title.trim(), e.why.trim(), a.file, a.side, a.start_line, a.end_line],
    )
    .map_err(err)?;
    Ok(conn.last_insert_rowid())
}

/// Checks a new Finding against `pr`'s Review without adding it.
pub fn check_new(conn: &Connection, pr: &str, f: &NewFinding) -> Result<(), String> {
    check(&f.edit)?;
    let review = review::load(conn, pr)?.ok_or("This PR has no Review yet; generate one first.")?;
    check_place(&review, &f.category, &f.anchor)
}

/// Checks a category and an anchor on a file the Review's diff changes.
pub fn check_place(review: &review::Review, category: &str, a: &Anchor) -> Result<(), String> {
    if !CATEGORIES.contains(&category) {
        return Err(format!("{category:?} is not a category."));
    }
    let changes = review.sections.iter().flat_map(|s| &s.changes).chain(&review.unexplained);
    if !changes.into_iter().any(|c| c.file == a.file) {
        return Err(format!("{} is not in this Review's diff.", a.file));
    }
    // shortcut: lines are not checked against the file's length; add it if out-of-file anchors show up.
    match (a.side.as_deref(), a.start_line, a.end_line) {
        (None, None, None) => Ok(()),
        (Some("old" | "new"), Some(s), Some(e)) if s >= 1 && e >= s => Ok(()),
        (Some("old" | "new"), _, _) => Err("The lines must be a range from line 1 up.".into()),
        _ => Err("A line anchor needs a side (old or new) and its lines.".into()),
    }
}

/// Rewrites Finding `id` and marks it edited. An improvement drops the Pre-existing flag.
pub fn edit(conn: &Connection, id: i64, e: &FindingEdit) -> Result<(), String> {
    check(e)?;
    let rows = conn
        .execute(
            "UPDATE findings SET kind = ?2, severity = ?3, title = ?4, why = ?5, edited = 1,
                    pre_existing = pre_existing AND ?2 = 'problem'
             WHERE id = ?1",
            params![id, e.kind, e.severity, e.title.trim(), e.why.trim()],
        )
        .map_err(err)?;
    found(id, rows)
}
