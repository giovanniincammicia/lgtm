//! Reviews: what a Run's agent may submit through the ReviewServer's tools (every call
//! validated, every error worded so the agent can fix its call), and the Review the
//! workspace reads back.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    agent::{RateLimit, Tokens},
    diagrams,
    diff::PrDiff,
    inbox::Size,
    mcp::{self, Tool},
    repos,
    spawn::Spawner,
    store::Store,
};

pub const SECTION_KINDS: [&str; 8] =
    ["ui", "logic", "data_schema", "api", "tests", "config_infra", "docs", "dependencies"];
pub const IMPACTS: [&str; 3] = ["green", "amber", "red"];
pub const CATEGORIES: [&str; 8] = [
    "correctness", "security", "breaking_change", "error_handling", "data_integrity", "performance", "tests",
    "maintainability",
];
const MAX_SECTIONS: i64 = 7;
const MIN_SECTIONS: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Queued,
    Running,
    Complete,
    Incomplete,
    Interrupted,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            RunState::Queued => "queued",
            RunState::Running => "running",
            RunState::Complete => "complete",
            RunState::Incomplete => "incomplete",
            RunState::Interrupted => "interrupted",
        }
    }

    fn parse(s: &str) -> RunState {
        match s {
            "queued" => RunState::Queued,
            "running" => RunState::Running,
            "complete" => RunState::Complete,
            "interrupted" => RunState::Interrupted,
            _ => RunState::Incomplete,
        }
    }
}

/// A PR's Review as the workspace shows it: the Run it comes from and what that Run submitted.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Review {
    /// The PR's node id.
    pub pr: String,
    pub run: Run,
    /// In explanation order.
    pub sections: Vec<Section>,
    /// Changes no Section explains yet (only an Incomplete Run leaves any).
    pub unexplained: Vec<ChangeNote>,
    /// Most severe first (must fix, should fix, improvement), then most confident.
    pub findings: Vec<Finding>,
    pub tour: Tour,
    /// `incomplete` or `interrupted` when a Run newer than `run` ended so; set by `load` only.
    pub last_failed: Option<String>,
}

/// Where the user is in a Review's tour: the page open (`overview` or a Section id) and the
/// pages seen so far. Kept per Review; starts over when another Run's Sections are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tour {
    pub page: String,
    pub visited: Vec<String>,
}

impl Default for Tour {
    fn default() -> Tour {
        Tour { page: "overview".into(), visited: vec![] }
    }
}

/// Why `pr`'s Review can't be deleted now, if it can't: there is none, or a Run is queued or running.
pub fn deletable(conn: &Connection, pr: &str) -> Result<(), String> {
    let busy: Option<bool> = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM runs WHERE runs.review_id = reviews.id AND state IN ('queued', 'running'))
             FROM reviews WHERE pr_id = ?1",
            [pr],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    match busy {
        None => Err("This PR has no Review to delete.".into()),
        Some(true) => Err("This Review is queued or updating; wait for it to end.".into()),
        Some(false) => Ok(()),
    }
}

/// Deletes `pr`'s Review with every Run, Section and Finding, and keeps auto-review off the
/// PR from now on. Refused while a Run is queued or running.
pub fn delete(conn: &Connection, pr: &str) -> Result<(), String> {
    deletable(conn, pr)?;
    conn.execute("DELETE FROM reviews WHERE pr_id = ?1", [pr]).map_err(err)?;
    conn.execute("UPDATE prs SET review_deleted = 1 WHERE id = ?1", [pr]).map_err(err)?;
    Ok(())
}

/// The stored tour, tagged with the Run whose Sections it walks.
#[derive(Serialize, Deserialize)]
struct StoredTour {
    run: i64,
    #[serde(flatten)]
    tour: Tour,
}

/// Opens `page` of `pr`'s Review and records it as visited.
pub fn visit(conn: &Connection, pr: &str, page: &str) -> Result<Tour, String> {
    let review = load(conn, pr)?.ok_or("This PR has no Review.")?;
    if page != "overview" && !review.sections.iter().any(|s| s.id == page) {
        return Err(format!("This Review has no page {page:?}."));
    }
    let mut tour = review.tour;
    // The page being left counts too: the tour lands on the Overview without a visit.
    for p in [tour.page.clone(), page.to_owned()] {
        if !tour.visited.contains(&p) {
            tour.visited.push(p);
        }
    }
    tour.page = page.to_owned();
    let stored = serde_json::to_string(&StoredTour { run: review.run.id, tour: tour.clone() }).map_err(|e| e.to_string())?;
    conn.execute("UPDATE reviews SET tour = ?2 WHERE pr_id = ?1", params![pr, stored]).map_err(err)?;
    Ok(tour)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    pub id: i64,
    pub state: RunState,
    /// The alias asked for, and the model it resolved to.
    pub model: String,
    pub model_id: Option<String>,
    /// The model's name as the CLI gave it, e.g. "Opus 5.5".
    pub model_name: Option<String>,
    pub effort: Option<String>,
    pub head_sha: Option<String>,
    pub base_sha: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// Why it ended without finalizing, when known (a prompt that doesn't render, a crash).
    pub error: Option<String>,
    /// The 2–4 sentence PR summary.
    pub summary: Option<String>,
    pub impact: Option<String>,
    pub impact_reason: Option<String>,
    pub merge_confidence: Option<i64>,
    pub merge_reasons: Vec<String>,
    /// Changed files no Section explains in depth.
    pub uncovered_files: Vec<String>,
    pub tokens: Option<Tokens>,
    /// The CLI's list-price estimate, not a bill.
    pub cost_estimate_usd: Option<f64>,
    /// The prompt came from the user's edited template.
    pub prompt_edited: bool,
    /// The subscription windows as the Run left them.
    pub rate_limit: Option<RateLimit>,
    /// The bundled diagram skill's version the Run used; None on a Run from before it was bundled
    /// whose user hadn't installed it.
    pub diagram_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// The id the agent used (`s1`, `s2`, …).
    pub id: String,
    pub title: String,
    /// One of `SECTION_KINDS`.
    pub kind: String,
    pub explanation: String,
    pub impact: Option<String>,
    pub impact_reason: Option<String>,
    pub changes: Vec<ChangeNote>,
    /// Summed over its Changes.
    pub additions: u64,
    pub deletions: u64,
    pub size: Size,
    /// The sanitized diagram HTML, shown in a script-less sandboxed frame.
    pub diagram: Option<String>,
    /// Why there is no diagram; None when there is one.
    pub no_diagram: Option<String>,
    /// The same diagram drawn for the code before the PR; None when the agent drew none.
    pub diagram_before: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChangeNote {
    pub id: String,
    pub file: String,
    pub old_start: i64,
    pub new_start: i64,
    pub additions: i64,
    pub deletions: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub id: i64,
    /// `problem` or `improvement`.
    pub kind: String,
    /// `must_fix` or `should_fix`; problems only.
    pub severity: Option<String>,
    pub pre_existing: bool,
    pub category: String,
    pub confidence: f64,
    pub title: String,
    pub why: String,
    pub evidence: String,
    pub proposed_code: Option<String>,
    pub anchor: Anchor,
    /// `open` or `ignored`.
    pub state: String,
    pub manual: bool,
    pub edited: bool,
    /// Changed by an applied Proposal.
    pub edited_via_chat: bool,
    /// Why an applied ignore Proposal ignored it.
    pub ignore_reason: Option<String>,
    /// A re-run found it fixed: shown collapsed under "Resolved".
    pub resolved: bool,
    /// On a re-run: `new`, `still_open` or `resolved`. None on a first Run and for manual Findings.
    pub marker: Option<String>,
    /// The Section of the Change it sits on, else of the nearest Change in its file; None
    /// when no Change touches its file.
    pub section: Option<String>,
    /// Set once it went to GitHub; kept until the user removes it.
    pub posted: Option<Posted>,
    /// Set once an Issue was created from it.
    pub issue: Option<IssueBadge>,
}

/// An Issue badge: the Issue created from the Finding.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueBadge {
    pub number: i64,
    pub id: String,
    pub url: String,
}

/// A Posted badge: what GitHub made of the Finding, and the commit it was posted against.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Posted {
    /// `review_comment`, `pr_comment` or `issue`.
    pub kind: String,
    pub id: String,
    pub url: String,
    pub commit: String,
}

/// A line range on one side of the diff, or a whole file when `side` is None.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub file: String,
    pub side: Option<String>,
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
}

/// The Section a Finding at `a` belongs to: the one whose Change is closest to its lines
/// (0 when they overlap; a whole-file anchor is 0 from every Change in the file). Ties go
/// to the earlier Section.
fn section_of(sections: &[Section], a: &Anchor) -> Option<String> {
    let distance = |c: &ChangeNote| -> i64 {
        let (Some(side), Some(start), Some(end)) = (a.side.as_deref(), a.start_line, a.end_line) else { return 0 };
        let (first, n) = if side == "old" { (c.old_start, c.deletions) } else { (c.new_start, c.additions) };
        let last = first + (n - 1).max(0);
        (first - end).max(start - last).max(0)
    };
    sections
        .iter()
        .flat_map(|s| s.changes.iter().filter(|c| c.file == a.file).map(move |c| (distance(c), &s.id)))
        .min_by_key(|(d, _)| *d)
        .map(|(_, id)| id.clone())
}

/// The Review of `pr` the workspace shows: from its latest Complete Run, else its latest
/// Incomplete one. None when it has neither.
pub fn load(conn: &Connection, pr: &str) -> Result<Option<Review>, String> {
    let shown = conn
        .query_row(
            "SELECT runs.id FROM runs JOIN reviews ON reviews.id = runs.review_id
             WHERE reviews.pr_id = ?1 AND runs.state IN ('complete', 'incomplete')
             ORDER BY runs.state = 'complete' DESC, runs.id DESC LIMIT 1",
            [pr],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(err)?;
    let Some(id) = shown else { return Ok(None) };
    let Some(mut review) = load_run(conn, pr, id)? else { return Ok(None) };
    review.last_failed = conn
        .query_row(
            "SELECT state FROM runs WHERE review_id = (SELECT review_id FROM runs WHERE id = ?1) AND id > ?1
             AND state IN ('incomplete', 'interrupted') ORDER BY id DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    Ok(Some(review))
}

/// The Findings a re-run of `pr` must mark: those of the shown Review that a Run made and
/// that aren't resolved, Ignored ones included (so a returning one stays Ignored).
pub fn prior(conn: &Connection, pr: &str) -> Result<Vec<Finding>, String> {
    let findings = load(conn, pr)?.map(|r| r.findings).unwrap_or_default();
    Ok(findings.into_iter().filter(|f| !f.manual && !f.resolved).collect())
}

/// `pr`'s ended Runs, oldest first: the workspace's timeline.
pub fn ended_runs(conn: &Connection, pr: &str) -> Result<Vec<Run>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT runs.id FROM runs JOIN reviews ON reviews.id = runs.review_id
             WHERE reviews.pr_id = ?1 AND runs.state IN ('complete', 'incomplete', 'interrupted') ORDER BY runs.id",
        )
        .map_err(err)?;
    let ids = stmt.query_map([pr], |r| r.get::<_, i64>(0)).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    ids.into_iter().filter_map(|id| run(conn, id).transpose()).collect()
}

/// The Review of `pr` as Run `id` left it; None when that Run isn't one of `pr`'s.
pub fn load_run(conn: &Connection, pr: &str, id: i64) -> Result<Option<Review>, String> {
    let ours: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM runs JOIN reviews ON reviews.id = runs.review_id WHERE runs.id = ?1 AND reviews.pr_id = ?2)",
            params![id, pr],
            |r| r.get(0),
        )
        .map_err(err)?;
    if !ours {
        return Ok(None);
    }
    let run = run(conn, id)?.ok_or("that version of the Review is gone")?;

    let mut changes: BTreeMap<Option<i64>, Vec<ChangeNote>> = BTreeMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT section_id, id, file, old_start, new_start, additions, deletions, note FROM changes
             WHERE run_id = ?1 ORDER BY position",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([id], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                ChangeNote {
                    id: r.get(1)?,
                    file: r.get(2)?,
                    old_start: r.get(3)?,
                    new_start: r.get(4)?,
                    additions: r.get(5)?,
                    deletions: r.get(6)?,
                    note: r.get(7)?,
                },
            ))
        })
        .map_err(err)?;
    for row in rows {
        let (section, change) = row.map_err(err)?;
        changes.entry(section).or_default().push(change);
    }

    let mut stmt = conn
        .prepare(
            "SELECT id, key, title, kind, explanation, impact, impact_reason, diagram, no_diagram, diagram_before FROM sections
             WHERE run_id = ?1 ORDER BY position, id",
        )
        .map_err(err)?;
    let sections = stmt
        .query_map([id], |r| {
            Ok(Section {
                changes: changes.remove(&Some(r.get(0)?)).unwrap_or_default(),
                id: r.get(1)?,
                title: r.get(2)?,
                kind: r.get(3)?,
                explanation: r.get(4)?,
                impact: r.get(5)?,
                impact_reason: r.get(6)?,
                additions: 0,
                deletions: 0,
                size: Size::S,
                diagram: r.get(7)?,
                no_diagram: r.get(8)?,
                diagram_before: r.get(9)?,
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let sections: Vec<Section> = sections
        .into_iter()
        .map(|mut s| {
            s.additions = s.changes.iter().map(|c| c.additions as u64).sum();
            s.deletions = s.changes.iter().map(|c| c.deletions as u64).sum();
            s.size = Size::of_section(s.additions + s.deletions);
            if s.diagram.is_none() && s.no_diagram.is_none() {
                s.no_diagram = Some(match run.diagram_version {
                    // Runs from before the skill was bundled, when it wasn't installed.
                    None => "Diagrams weren't available when this Review ran.".into(),
                    Some(_) => "The agent drew no diagram for this Section.".into(),
                });
            }
            s
        })
        .collect();

    let mut stmt = conn
        .prepare(
            "SELECT id, kind, severity, pre_existing, category, confidence, title, why, evidence, proposed_code,
                    file, side, start_line, end_line, state, manual, edited,
                    match_result IS 'resolved',
                    CASE WHEN manual THEN NULL WHEN match_result IS NOT NULL THEN match_result
                         WHEN EXISTS (SELECT 1 FROM runs r WHERE r.review_id = findings.review_id AND r.id < findings.run_id
                                      AND r.state IN ('complete', 'incomplete')) THEN 'new' END,
                    posted_kind, posted_id, posted_url, posted_commit, edited_via_chat, ignore_reason, issue_number, issue_id, issue_url
             FROM findings WHERE run_id = ?1 OR (manual = 1 AND review_id = (SELECT review_id FROM runs WHERE id = ?1))
             ORDER BY CASE severity WHEN 'must_fix' THEN 0 WHEN 'should_fix' THEN 1 ELSE 2 END, confidence DESC, id",
        )
        .map_err(err)?;
    let findings = stmt
        .query_map([id], |r| {
            Ok(Finding {
                id: r.get(0)?,
                kind: r.get(1)?,
                severity: r.get(2)?,
                pre_existing: r.get(3)?,
                category: r.get(4)?,
                confidence: r.get(5)?,
                title: r.get(6)?,
                why: r.get(7)?,
                evidence: r.get(8)?,
                proposed_code: r.get(9)?,
                anchor: Anchor { file: r.get(10)?, side: r.get(11)?, start_line: r.get(12)?, end_line: r.get(13)? },
                state: r.get(14)?,
                manual: r.get(15)?,
                edited: r.get(16)?,
                edited_via_chat: r.get(23)?,
                ignore_reason: r.get(24)?,
                resolved: r.get(17)?,
                marker: r.get(18)?,
                section: None,
                posted: match r.get::<_, Option<String>>(19)? {
                    Some(kind) => Some(Posted { kind, id: r.get(20)?, url: r.get(21)?, commit: r.get(22)? }),
                    None => None,
                },
                issue: match r.get::<_, Option<i64>>(25)? {
                    Some(number) => Some(IssueBadge { number, id: r.get(26)?, url: r.get(27)? }),
                    None => None,
                },
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;

    let findings = findings
        .into_iter()
        .map(|mut f| {
            f.section = section_of(&sections, &f.anchor);
            f
        })
        .collect();

    let stored: Option<String> =
        conn.query_row("SELECT tour FROM reviews WHERE pr_id = ?1", [pr], |r| r.get(0)).map_err(err)?;
    let tour = stored
        .and_then(|j| serde_json::from_str::<StoredTour>(&j).ok())
        .filter(|t| t.run == run.id)
        .map(|t| t.tour)
        .unwrap_or_default();

    Ok(Some(Review {
        tour,
        pr: pr.to_owned(),
        run,
        sections,
        unexplained: changes.remove(&None).unwrap_or_default(),
        findings,
        last_failed: None,
    }))
}

/// One row of a Run's progress timeline.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    /// RFC 3339, UTC.
    pub at: String,
    /// `started` (the agent is up), `tool` (a tool call), `section` (a Section added),
    /// `warning`, or `ended` (with why, when it didn't finish).
    pub phase: String,
    pub tool: Option<String>,
    /// A Section's title, the file or pattern a tool looked at, a warning's text.
    pub detail: Option<String>,
    pub error: Option<String>,
}

/// A Run's progress so far, oldest first.
pub fn progress(conn: &Connection, run: i64) -> Result<Vec<Progress>, String> {
    let mut stmt = conn
        .prepare("SELECT at, phase, tool, detail, error FROM run_events WHERE run_id = ?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    stmt.query_map([run], |r| {
        Ok(Progress { at: r.get(0)?, phase: r.get(1)?, tool: r.get(2)?, detail: r.get(3)?, error: r.get(4)? })
    })
    .and_then(|rows| rows.collect())
    .map_err(|e| e.to_string())
}

/// Adds a row to a Run's progress timeline.
pub fn record(conn: &Connection, run: i64, at: &str, phase: &str, tool: Option<&str>, detail: Option<&str>) {
    let _ = conn.execute(
        "INSERT INTO run_events (run_id, at, phase, tool, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![run, at, phase, tool, detail],
    );
}

/// The prompt a Run's agent was given, exactly; None before it was rendered.
pub fn prompt(conn: &Connection, run: i64) -> Result<Option<String>, String> {
    conn.query_row("SELECT prompt FROM runs WHERE id = ?1", [run], |r| r.get(0))
        .optional()
        .map(Option::flatten)
        .map_err(|e| e.to_string())
}

/// One Run as stored, None when there is no such Run.
pub fn run(conn: &Connection, id: i64) -> Result<Option<Run>, String> {
    conn
        .query_row(
            "SELECT id, state, model, model_id, effort, head_sha, base_sha, started_at, ended_at, error, summary, impact,
                    impact_reason, merge_confidence, merge_reasons, uncovered_files, usage, cost_estimate_usd, prompt_edited, model_name, rate_limit,
                    diagram_version
             FROM runs WHERE id = ?1",
            [id],
            |r| {
                let list = |i: usize| -> rusqlite::Result<Vec<String>> {
                    Ok(r.get::<_, Option<String>>(i)?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
                };
                Ok(Run {
                    id: r.get(0)?,
                    state: RunState::parse(&r.get::<_, String>(1)?),
                    model: r.get(2)?,
                    model_id: r.get(3)?,
                    effort: r.get(4)?,
                    head_sha: r.get(5)?,
                    base_sha: r.get(6)?,
                    started_at: r.get(7)?,
                    ended_at: r.get(8)?,
                    error: r.get(9)?,
                    summary: r.get(10)?,
                    impact: r.get(11)?,
                    impact_reason: r.get(12)?,
                    merge_confidence: r.get(13)?,
                    merge_reasons: list(14)?,
                    uncovered_files: list(15)?,
                    tokens: r.get::<_, Option<String>>(16)?.and_then(|j| serde_json::from_str(&j).ok()),
                    cost_estimate_usd: r.get(17)?,
                    prompt_edited: r.get(18)?,
                    model_name: r.get(19)?,
                    rate_limit: r.get::<_, Option<String>>(20)?.and_then(|j| serde_json::from_str(&j).ok()),
                    diagram_version: r.get(21)?,
                })
            },
        )
        .optional()
        .map_err(err)
}

/// What the server knows about the Run it serves.
pub struct RunInfo {
    pub run_id: i64,
    pub review_id: i64,
    pub diff: PrDiff,
    pub spawner: Arc<Spawner>,
    pub worktree: PathBuf,
    pub token: String,
    /// On a re-run, the earlier Findings the agent must mark (row ids).
    pub prior: Vec<i64>,
}

/// One tool call's view: the store and the Run.
pub struct Ctx<'a> {
    pub conn: &'a Connection,
    pub run: &'a RunInfo,
}

/// Serves the Run's agent on `stream` until it disconnects. Each call is logged as a Run
/// event; once `finalize` succeeds, `finalized` holds when, and later calls are refused.
pub fn serve(
    stream: mcp::Stream,
    store: &Mutex<Store>,
    run: &RunInfo,
    finalized: &Mutex<Option<Instant>>,
    now: impl Fn() -> String,
) {
    mcp::serve(stream, "review", TOOLS, |tool, args| {
        if finalized.lock().unwrap().is_some() {
            return Err("This Review is already finalized; nothing more can be submitted.".into());
        }
        let store = store.lock().unwrap();
        let reply = (tool.call)(store.conn(), run, args);
        // A Section shows on the timeline as it arrives.
        let (phase, detail) = match tool.name {
            "add_section" if reply.is_ok() => ("section", args["title"].as_str()),
            _ => ("tool", None),
        };
        let _ = store.conn().execute(
            "INSERT INTO run_events (run_id, at, phase, tool, detail, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![run.run_id, now(), phase, tool.name, detail, reply.as_ref().err()],
        );
        if tool.name == "finalize" && reply.is_ok() {
            *finalized.lock().unwrap() = Some(Instant::now());
        }
        reply
    });
}

/// The ReviewServer's tools. Schemas, enums and descriptions are fixed here; prompts only
/// describe them. Add a tool by adding an entry.
pub const TOOLS: &[Tool<RunInfo>] = &[
    Tool {
        name: "add_section",
        description: "Add one Section of the Review: a slice of the PR explained as a unit. A Review has 2 to 7 \
            Sections; add them in explanation order (contract, implementation, call sites, UI, tests), or pass \
            `position` to insert one. Returns the Section's id for explain_change and set_impact.",
        schema: || {
            json!({ "type": "object", "required": ["title", "kind", "explanation"], "properties": {
                "title": { "type": "string", "description": "A short name, such as \"Token refresh\"." },
                "kind": { "type": "string", "enum": SECTION_KINDS, "description": "The Section's one primary kind." },
                "explanation": { "type": "string", "description": "What this slice now does and why the PR needs it, in 2-4 plain sentences with no code names." },
                "impact": { "type": "string", "enum": IMPACTS, "description": "The Section's Impact; can also be set later with set_impact." },
                "impact_reason": { "type": "string", "description": "One line naming the Impact's trigger; required with `impact`." },
                "position": { "type": "integer", "minimum": 1, "description": "Where to insert it (1 = first). Default: after the others." }
            } })
        },
        call: add_section,
    },
    Tool {
        name: "explain_change",
        description: "Put one Change (by its ID from the manifest) in a Section, with a one-line plain explanation \
            of what it does. Every Change needs exactly one; calling again for a Change replaces its Section and line.",
        schema: || {
            json!({ "type": "object", "required": ["change_id", "section_id", "note"], "properties": {
                "change_id": { "type": "string", "description": "A Change ID from the manifest, copied exactly." },
                "section_id": { "type": "string", "description": "The id add_section returned, such as \"s1\"." },
                "note": { "type": "string", "description": "One line: what the Change achieves and why, in plain words rather than code names." }
            } })
        },
        call: explain_change,
    },
    Tool {
        name: "add_finding",
        description: "Add one Finding, anchored to a line range on one side of the diff or to a whole file of the \
            diff. A problem needs a severity (must_fix or should_fix) and may be pre_existing; an improvement takes \
            neither. Returns the Finding's id.",
        schema: || {
            json!({ "type": "object", "required": ["kind", "anchor", "category", "confidence", "title", "why", "evidence"], "properties": {
                "kind": { "type": "string", "enum": ["problem", "improvement"] },
                "anchor": { "type": "object", "required": ["file"], "properties": {
                    "file": { "type": "string", "description": "A file path in this PR's diff." },
                    "side": { "type": "string", "enum": ["new", "old"], "description": "new = the PR's version, old = the base's. Omit with the lines to anchor the whole file." },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                } },
                "category": { "type": "string", "enum": CATEGORIES },
                "confidence": { "type": "number", "minimum": 0, "maximum": 1, "description": "Your probability that the Finding is real." },
                "title": { "type": "string", "description": "One line." },
                "why": { "type": "string", "description": "Why it was flagged: problem, consequence, fix." },
                "evidence": { "type": "string", "description": "The few lines that show it." },
                "proposed_code": { "type": "string", "description": "A drop-in replacement for the anchored lines." },
                "severity": { "type": "string", "enum": ["must_fix", "should_fix"], "description": "Problems only." },
                "pre_existing": { "type": "boolean", "description": "Problems only: the PR touches the code but did not cause the problem." }
            } })
        },
        call: add_finding,
    },
    Tool {
        name: "set_impact",
        description: "Set an Impact (red, amber or green, with a one-line reason). With `section_id`, for that \
            Section. Without it, for the whole PR, together with the PR's 2-4 sentence summary and, optionally, \
            the changed files no Section explains in depth. The PR's Impact must equal its worst Section's.",
        schema: || {
            json!({ "type": "object", "required": ["impact", "reason"], "properties": {
                "impact": { "type": "string", "enum": IMPACTS },
                "reason": { "type": "string", "description": "One line naming the trigger." },
                "section_id": { "type": "string", "description": "The Section to set; omit for the PR." },
                "summary": { "type": "string", "description": "PR only: what the PR does and why, in 2-4 sentences." },
                "uncovered_files": { "type": "array", "items": { "type": "string" }, "description": "PR only: changed files the Review doesn't explain in depth." }
            } })
        },
        call: set_impact,
    },
    Tool {
        name: "submit_merge_confidence",
        description: "Submit merge confidence: 1 Don't merge, 2 Risky, 3 Needs a look, 4 Likely fine, 5 Safe, with \
            1 to 3 reasons each citing a file, function or Finding. Above 2 is refused while a must_fix problem is open.",
        schema: || {
            json!({ "type": "object", "required": ["score", "reasons"], "properties": {
                "score": { "type": "integer", "minimum": 1, "maximum": 5 },
                "reasons": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 3 }
            } })
        },
        call: submit_merge_confidence,
    },
    Tool {
        name: "get_change",
        description: "Return one Change's diff lines by its ID from the manifest.",
        schema: || {
            json!({ "type": "object", "required": ["change_id"], "properties": {
                "change_id": { "type": "string", "description": "A Change ID from the manifest, copied exactly." }
            } })
        },
        call: get_change,
    },
    Tool {
        name: "get_base_file",
        description: "Return one file as it is on the PR's base, before the PR: what the code looked like before \
            it changed. Your working directory is the PR's head; use this for the old version of a file.",
        schema: || {
            json!({ "type": "object", "required": ["path"], "properties": {
                "path": { "type": "string", "description": "The file's path from the repo root, such as \"src/app.rs\"." }
            } })
        },
        call: get_base_file,
    },
    Tool {
        name: "get_diagram_guide",
        description: "Return how to draw one type of Section diagram: the diagram skill's rules, style guide, core \
            primitives and that type's reference, with this app's fixed choices first. Pick one or two types for the \
            whole Review and reuse them; call this once per type.",
        schema: || {
            json!({ "type": "object", "required": ["type"], "properties": {
                "type": { "type": "string", "description": "A diagram type, such as \"sequence\", \"flowchart\", \"architecture\" or \"state\"." }
            } })
        },
        call: get_diagram_guide,
    },
    Tool {
        name: "set_section_diagram",
        description: "Set a Section's diagram: one self-contained HTML document drawn per get_diagram_guide. Scripts, \
            event handlers, foreignObject and links to other documents are stripped, then the diagram skill's check \
            runs; a failed check is returned as this tool's error, to fix and resubmit. Calling again replaces it. \
            With `before: true` it sets the Section's before diagram instead: the same view of the code as it was \
            before the PR, which the reader opens side by side with the diagram.",
        schema: || {
            json!({ "type": "object", "required": ["section_id", "html"], "properties": {
                "section_id": { "type": "string", "description": "The id add_section returned, such as \"s1\"." },
                "html": { "type": "string", "description": "The whole diagram document." },
                "before": { "type": "boolean", "description": "Set the before-the-PR diagram instead of the Section's diagram." }
            } })
        },
        call: set_section_diagram,
    },
    Tool {
        name: "mark_prior_finding",
        description: "On a re-run: mark one earlier Finding (by its ID from the prompt's earlier Findings) \
            `resolved` when the problem is gone or the improvement was made, or `still_open` when it still applies. \
            A still_open Finding carries over as it is. Every earlier Finding must be marked before finalize; \
            marking one again replaces its mark.",
        schema: || {
            json!({ "type": "object", "required": ["finding_id", "result"], "properties": {
                "finding_id": { "type": "string", "description": "An earlier Finding's ID, such as \"f12\"." },
                "result": { "type": "string", "enum": ["resolved", "still_open"] }
            } })
        },
        call: mark_prior_finding,
    },
    Tool {
        name: "finalize",
        description: "Finish the Review. Succeeds only when it is whole: 2 to 7 Sections each with an Impact, every \
            Change explained in a Section, the PR's Impact (equal to its worst Section's) and summary, and merge \
            confidence. Otherwise it names everything missing; submit that and call it again.",
        schema: || json!({ "type": "object", "properties": {} }),
        call: finalize,
    },
];

fn add_section(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let title = text(args, "title")?;
    let kind = choice(args, "kind", &SECTION_KINDS)?;
    let explanation = text(args, "explanation")?;
    let (impact, reason) = impact_pair(args, "impact_reason")?;
    let run = cx.run.run_id;
    let count: i64 = cx.conn.query_row("SELECT count(*) FROM sections WHERE run_id = ?1", [run], |r| r.get(0)).map_err(err)?;
    if count >= MAX_SECTIONS {
        return Err(format!("A Review has at most {MAX_SECTIONS} Sections and this one has {count}: merge this into one of them."));
    }
    let position = match args.get("position").filter(|v| !v.is_null()) {
        None => count + 1,
        Some(v) => match v.as_i64() {
            Some(p) if p >= 1 => p.min(count + 1),
            _ => return Err("`position` must be a whole number from 1 (first).".into()),
        },
    };
    cx.conn.execute("UPDATE sections SET position = position + 1 WHERE run_id = ?1 AND position >= ?2", params![run, position]).map_err(err)?;
    // Keys are never reused within a Run, so the agent's ids stay valid.
    let key = format!("s{}", count + 1);
    cx.conn
        .execute(
            "INSERT INTO sections (run_id, key, position, title, kind, explanation, impact, impact_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![run, key, position, title, kind, explanation, impact, reason],
        )
        .map_err(err)?;
    Ok(format!("Added Section {key}. Use section_id \"{key}\" for its Changes and its Impact."))
}

fn explain_change(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let change = change_id(cx, args)?;
    let section = section(cx, text(args, "section_id")?)?;
    let note = text(args, "note")?;
    if note.contains('\n') {
        return Err("`note` must be one line.".into());
    }
    cx.conn
        .execute(
            "UPDATE changes SET section_id = ?3, note = ?4 WHERE run_id = ?1 AND id = ?2",
            params![cx.run.run_id, change, section, note],
        )
        .map_err(err)?;
    Ok(format!("Explained {change}."))
}

fn add_finding(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let kind = choice(args, "kind", &["problem", "improvement"])?;
    let category = choice(args, "category", &CATEGORIES)?;
    let confidence = match args.get("confidence").and_then(Value::as_f64) {
        Some(c) if (0.0..=1.0).contains(&c) => c,
        _ => return Err("`confidence` must be a number from 0 to 1.".into()),
    };
    let (title, why, evidence) = (text(args, "title")?, text(args, "why")?, text(args, "evidence")?);
    let proposed = opt_text(args, "proposed_code")?;
    let pre_existing = match args.get("pre_existing") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("`pre_existing` must be true or false.".into()),
    };
    let severity = opt_choice(args, "severity", &["must_fix", "should_fix"])?;
    match (kind, severity) {
        ("problem", None) => return Err("A problem needs `severity`: must_fix or should_fix.".into()),
        ("improvement", Some(_)) => {
            return Err("An improvement takes no `severity`: drop it, or make the Finding a problem.".into());
        }
        ("improvement", _) if pre_existing => {
            return Err("An improvement takes no `pre_existing`: drop it, or make the Finding a problem.".into());
        }
        _ => {}
    }
    let anchor = anchor(cx, args.get("anchor").unwrap_or(&Value::Null))?;
    cx.conn
        .execute(
            "INSERT INTO findings (review_id, run_id, kind, severity, pre_existing, category, confidence, title, why,
                                   evidence, proposed_code, file, side, start_line, end_line)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                cx.run.review_id, cx.run.run_id, kind, severity, pre_existing, category, confidence, title, why,
                evidence, proposed, anchor.file, anchor.side, anchor.start_line, anchor.end_line
            ],
        )
        .map_err(err)?;
    Ok(format!("Added Finding f{}.", cx.conn.last_insert_rowid()))
}

/// The anchor in `v`, checked against the diff's files and that side's line count.
fn anchor(cx: &Ctx, v: &Value) -> Result<Anchor, String> {
    if !v.is_object() {
        return Err("`anchor` is required: {\"file\", \"side\", \"start_line\", \"end_line\"}, or just {\"file\"} for a whole file.".into());
    }
    let file = text(v, "file").map_err(|_| "`anchor.file` is required: a file path in this PR's diff.".to_owned())?;
    let diff = &cx.run.diff;
    let Some(f) = diff.files.iter().find(|f| f.path == file) else {
        if diff.stripped.iter().any(|s| s.path == file) {
            return Err(format!("{file} is left out of the diff as noise; anchor to a file in the diff."));
        }
        return Err(format!("{file} is not in this PR's diff; anchor to one of its changed files, or to the closest line in one."));
    };
    let lines = ["side", "start_line", "end_line"].map(|k| v.get(k).filter(|x| !x.is_null()));
    if lines.iter().all(Option::is_none) {
        return Ok(Anchor { file: file.into(), side: None, start_line: None, end_line: None });
    }
    let side = choice(v, "side", &["new", "old"]).map_err(|e| format!("anchor: {e}"))?;
    let (Some(start), Some(end)) = (lines[1].and_then(Value::as_i64), lines[2].and_then(Value::as_i64)) else {
        return Err("anchor: `start_line` and `end_line` are both required with `side` (or drop all three for a whole file).".into());
    };
    if start < 1 || end < start {
        return Err(format!("anchor: lines {start}-{end} are not a range; start_line must be at least 1 and at most end_line."));
    }
    let (commit, path) = match side {
        "new" => (&diff.head, &f.path),
        _ => (&diff.base, f.prev_path.as_ref().unwrap_or(&f.path)),
    };
    let blob = format!("{commit}:{path}");
    let count = repos::git(&cx.run.spawner, &cx.run.worktree, &["cat-file", "blob", &blob], Some(&cx.run.token))
        .map(|t| t.lines().count() as i64)
        .map_err(|_| format!("anchor: {file} has no {side} side (it is added or deleted); anchor the other side."))?;
    if end > count {
        return Err(format!("anchor: the {side} side of {file} has {count} lines, so {start}-{end} is outside it."));
    }
    Ok(Anchor { file: file.into(), side: Some(side.into()), start_line: Some(start), end_line: Some(end) })
}

fn set_impact(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let impact = choice(args, "impact", &IMPACTS)?;
    let reason = text(args, "reason")?;
    let run = cx.run.run_id;
    if let Some(key) = opt_text(args, "section_id")? {
        for k in ["summary", "uncovered_files"] {
            if args.get(k).is_some_and(|v| !v.is_null()) {
                return Err(format!("`{k}` is for the PR: drop it, or drop `section_id`."));
            }
        }
        let section = section(cx, key)?;
        cx.conn
            .execute("UPDATE sections SET impact = ?2, impact_reason = ?3 WHERE id = ?1", params![section, impact, reason])
            .map_err(err)?;
        return Ok(format!("Set the Impact of {key}."));
    }
    let summary = text(args, "summary").map_err(|_| {
        "`summary` is required for the PR's Impact: 2-4 sentences on what the PR does and why (or pass `section_id` to set a Section's).".to_owned()
    })?;
    let uncovered: Vec<String> = match args.get("uncovered_files").filter(|v| !v.is_null()) {
        None => vec![],
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| "`uncovered_files` must be a list of file paths.".to_owned())?,
    };
    if let Some(f) = uncovered.iter().find(|f| !cx.run.diff.files.iter().any(|d| &d.path == *f)) {
        return Err(format!("`uncovered_files`: {f} is not a file in this PR's diff."));
    }
    let uncovered = serde_json::to_string(&uncovered).map_err(|e| e.to_string())?;
    cx.conn
        .execute(
            "UPDATE runs SET impact = ?2, impact_reason = ?3, summary = ?4, uncovered_files = ?5 WHERE id = ?1",
            params![run, impact, reason, summary, uncovered],
        )
        .map_err(err)?;
    Ok("Set the PR's Impact and summary.".into())
}

fn submit_merge_confidence(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let score = match args.get("score").and_then(Value::as_i64) {
        Some(s) if (1..=5).contains(&s) => s,
        _ => return Err("`score` must be a whole number from 1 to 5.".into()),
    };
    let reasons: Vec<String> = args
        .get("reasons")
        .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
        .ok_or("`reasons` must be a list of 1 to 3 reasons.")?;
    if !(1..=3).contains(&reasons.len()) || reasons.iter().any(|r| r.trim().is_empty()) {
        return Err(format!("`reasons` must hold 1 to 3 non-empty reasons; it has {}.", reasons.len()));
    }
    if score > 2
        && let Some(f) = open_must_fix(cx)?
    {
        return Err(format!("Merge confidence is capped at 2 while a must_fix problem is open ({f}): submit 1 or 2."));
    }
    let reasons = serde_json::to_string(&reasons).map_err(|e| e.to_string())?;
    cx.conn
        .execute("UPDATE runs SET merge_confidence = ?2, merge_reasons = ?3 WHERE id = ?1", params![cx.run.run_id, score, reasons])
        .map_err(err)?;
    Ok(format!("Merge confidence set to {score}."))
}

fn get_change(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let id = change_id(cx, args)?;
    let c = cx.run.diff.changes.iter().find(|c| c.id == id).ok_or_else(|| format!("no Change {id}"))?;
    Ok(format!(
        "{} {} @@ -{},{} +{},{} @@\n{}",
        c.id, c.file, c.old_start, c.deletions, c.new_start, c.additions, c.text
    ))
}

/// Larger base files are refused rather than filling the agent's context.
const BASE_FILE_MAX: usize = 256 * 1024;

fn get_base_file(_: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let path = text(args, "path")?.trim_start_matches("./");
    // `<sha>:<path>` names a blob in the base tree; nothing outside the repo is reachable.
    let rev = format!("{}:{path}", run.diff.base);
    let body = repos::git(&run.spawner, &run.worktree, &["cat-file", "blob", &rev], Some(&run.token))
        .map_err(|_| format!("There is no file {path:?} on the base; it may be new in this PR."))?;
    if body.len() > BASE_FILE_MAX {
        return Err(format!("{path} is over {} KB on the base; read the Changes instead.", BASE_FILE_MAX / 1024));
    }
    Ok(body)
}

/// The columns a Finding's copy on a re-run takes as they are: the agent's text and the
/// user's work (Finding state, edits, Ignore reason, Posted/Issue badge).
const CARRIED: &str = "review_id, kind, severity, pre_existing, category, confidence, title, why, evidence, proposed_code, \
    file, side, start_line, end_line, state, ignore_reason, edited, manual, edited_via_chat, \
    posted_kind, posted_id, posted_url, posted_commit, issue_number, issue_id, issue_url";

fn mark_prior_finding(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let key = text(args, "finding_id")?;
    let result = choice(args, "result", &["resolved", "still_open"])?;
    let id = key.strip_prefix('f').and_then(|n| n.parse::<i64>().ok()).filter(|id| run.prior.contains(id)).ok_or_else(|| {
        let ids: Vec<String> = run.prior.iter().map(|id| format!("f{id}")).collect();
        match ids.is_empty() {
            true => format!("{key} is not one of the earlier Findings: this Run has none to mark."),
            false => format!("{key} is not one of the earlier Findings; mark one of {}.", ids.join(", ")),
        }
    })?;
    let marked = conn
        .execute(
            "UPDATE findings SET match_result = ?3 WHERE run_id = ?1 AND prior_finding_id = ?2",
            params![run.run_id, id, result],
        )
        .map_err(err)?;
    if marked == 0 {
        conn.execute(
            &format!(
                "INSERT INTO findings (run_id, prior_finding_id, match_result, {CARRIED})
                 SELECT ?1, id, ?3, {CARRIED} FROM findings WHERE id = ?2"
            ),
            params![run.run_id, id, result],
        )
        .map_err(err)?;
    }
    Ok(format!("Marked {key} {result}."))
}

/// Brings the user's latest work on each earlier Finding to its copy in `run`: what they did
/// while the Run ran counts too.
pub fn carry_over(conn: &Connection, run: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE findings SET (state, ignore_reason, kind, severity, pre_existing, title, why, edited, edited_via_chat,
                              category, confidence, proposed_code, file, side, start_line, end_line, posted_kind, posted_id, posted_url, posted_commit,
                              issue_number, issue_id, issue_url) =
            (SELECT p.state, p.ignore_reason, p.kind, p.severity, p.pre_existing, p.title, p.why, p.edited, p.edited_via_chat,
                    p.category, p.confidence, p.proposed_code, p.file, p.side, p.start_line, p.end_line, p.posted_kind, p.posted_id, p.posted_url, p.posted_commit,
                    p.issue_number, p.issue_id, p.issue_url
             FROM findings p WHERE p.id = findings.prior_finding_id)
         WHERE run_id = ?1 AND prior_finding_id IN (SELECT id FROM findings)",
        [run],
    )
    .map(drop)
    .map_err(err)
}

fn get_diagram_guide(_: &Connection, _: &RunInfo, args: &Value) -> Result<String, String> {
    let kind = text(args, "type")?;
    diagrams::guide(kind)
}

fn set_section_diagram(conn: &Connection, run: &RunInfo, args: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let key = text(args, "section_id")?;
    let section = section(cx, key)?;
    let html = diagrams::sanitize(text(args, "html")?);
    let before = match args.get("before") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("`before` must be true or false.".into()),
    };
    if before {
        diagrams::check(&html)?;
        conn.execute("UPDATE sections SET diagram_before = ?2 WHERE id = ?1", params![section, html]).map_err(err)?;
        return Ok(format!("Set the before diagram of {key}."));
    }
    if let Err(e) = diagrams::check(&html) {
        // Shown only while the Section has no accepted diagram.
        conn.execute("UPDATE sections SET no_diagram = ?2 WHERE id = ?1 AND diagram IS NULL", params![section, e])
            .map_err(err)?;
        return Err(e);
    }
    conn.execute("UPDATE sections SET diagram = ?2, no_diagram = NULL WHERE id = ?1", params![section, html])
        .map_err(err)?;
    Ok(format!("Set the diagram of {key}."))
}

fn finalize(conn: &Connection, run: &RunInfo, _: &Value) -> Result<String, String> {
    let cx = &Ctx { conn, run };
    let run = cx.run.run_id;
    let mut missing = Vec::new();
    let sections: Vec<(String, Option<String>)> = {
        let mut stmt = cx.conn.prepare("SELECT key, impact FROM sections WHERE run_id = ?1 ORDER BY position").map_err(err)?;
        stmt.query_map([run], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?
    };
    let n = sections.len() as i64;
    if !(MIN_SECTIONS..=MAX_SECTIONS).contains(&n) {
        missing.push(format!("A Review needs {MIN_SECTIONS} to {MAX_SECTIONS} Sections; this one has {n} (add_section)."));
    }
    let no_impact: Vec<&str> = sections.iter().filter(|s| s.1.is_none()).map(|s| s.0.as_str()).collect();
    if !no_impact.is_empty() {
        missing.push(format!("Sections without an Impact: {} (set_impact with section_id).", no_impact.join(", ")));
    }
    let unexplained: Vec<String> = {
        let mut stmt = cx.conn.prepare("SELECT id FROM changes WHERE run_id = ?1 AND note IS NULL ORDER BY position").map_err(err)?;
        stmt.query_map([run], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?
    };
    if !unexplained.is_empty() {
        missing.push(format!("Changes not yet explained in a Section: {} (explain_change).", unexplained.join(", ")));
    }
    let (impact, confidence): (Option<String>, Option<i64>) = cx
        .conn
        .query_row("SELECT impact, merge_confidence FROM runs WHERE id = ?1", [run], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?;
    let worst = sections.iter().filter_map(|s| s.1.as_deref()).max_by_key(|i| IMPACTS.iter().position(|x| x == i));
    match (&impact, worst) {
        (None, _) => missing.push("The PR's Impact and summary (set_impact without section_id).".into()),
        (Some(pr), Some(worst)) if pr != worst => missing.push(format!(
            "The PR's Impact is {pr} but its worst Section Impact is {worst}; the PR's Impact must equal it (set_impact)."
        )),
        _ => {}
    }
    let marked: Vec<i64> = {
        let mut stmt = cx.conn.prepare("SELECT prior_finding_id FROM findings WHERE run_id = ?1 AND prior_finding_id IS NOT NULL").map_err(err)?;
        stmt.query_map([run], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?
    };
    let unmarked: Vec<String> = cx.run.prior.iter().filter(|id| !marked.contains(id)).map(|id| format!("f{id}")).collect();
    if !unmarked.is_empty() {
        missing.push(format!("Earlier Findings not yet marked: {} (mark_prior_finding).", unmarked.join(", ")));
    }
    match confidence {
        None => missing.push("Merge confidence (submit_merge_confidence).".into()),
        Some(c) if c > 2 => {
            if let Some(f) = open_must_fix(cx)? {
                missing.push(format!("Merge confidence is {c}, but a must_fix problem is open ({f}): submit 1 or 2."));
            }
        }
        _ => {}
    }
    if !missing.is_empty() {
        return Err(format!("Not finalized. Still needed:\n- {}", missing.join("\n- ")));
    }
    Ok("The Review is finalized. You are done.".into())
}

/// The first open must_fix problem of this Run, as `f<id>`.
fn open_must_fix(cx: &Ctx) -> Result<Option<String>, String> {
    cx.conn
        .query_row(
            "SELECT id FROM findings WHERE run_id = ?1 AND kind = 'problem' AND severity = 'must_fix' AND state = 'open'
               AND match_result IS NOT 'resolved'
             ORDER BY id LIMIT 1",
            [cx.run.run_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map(|f| f.map(|id| format!("f{id}")))
        .map_err(err)
}

/// The `change_id` argument, once it is a Change of this Run's manifest.
fn change_id<'a>(cx: &Ctx, args: &'a Value) -> Result<&'a str, String> {
    let id = text(args, "change_id")?;
    match cx.run.diff.changes.iter().any(|c| c.id == id) {
        true => Ok(id),
        false => Err(format!("{id} is not a Change ID in the manifest; copy one exactly, such as {}.",
            cx.run.diff.changes.first().map_or("c0123456789", |c| c.id.as_str()))),
    }
}

/// The row id of this Run's Section `key`.
fn section(cx: &Ctx, key: &str) -> Result<i64, String> {
    cx.conn
        .query_row("SELECT id FROM sections WHERE run_id = ?1 AND key = ?2", params![cx.run.run_id, key], |r| r.get(0))
        .optional()
        .map_err(err)?
        .ok_or_else(|| format!("There is no Section {key:?}; use an id add_section returned, such as \"s1\"."))
}

/// An optional Impact with its required reason (`reason_key`).
fn impact_pair<'a>(args: &'a Value, reason_key: &str) -> Result<(Option<&'a str>, Option<&'a str>), String> {
    match opt_choice(args, "impact", &IMPACTS)? {
        None => Ok((None, None)),
        Some(i) => Ok((Some(i), Some(text(args, reason_key)?))),
    }
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    opt_text(args, key)?.ok_or_else(|| format!("`{key}` is required."))
}

fn opt_text<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim())),
        Some(_) => Err(format!("`{key}` must be text.")),
    }
}

fn choice<'a>(args: &'a Value, key: &str, allowed: &[&str]) -> Result<&'a str, String> {
    opt_choice(args, key, allowed)?.ok_or_else(|| format!("`{key}` is required: one of {}.", allowed.join(", ")))
}

fn opt_choice<'a>(args: &'a Value, key: &str, allowed: &[&str]) -> Result<Option<&'a str>, String> {
    match opt_text(args, key)? {
        Some(v) if !allowed.contains(&v) => Err(format!("`{key}` must be one of {}, not {v:?}.", allowed.join(", "))),
        v => Ok(v),
    }
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}
