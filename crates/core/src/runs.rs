//! Runs: one generation of a Review, from inputs to the prompt to the agent's teardown.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc::RecvTimeoutError,
    },
    thread,
    time::{Duration, Instant},
};

use interprocess::{TryClone, local_socket::traits::Listener as _};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::{
    agent::{self, AgentSpec, Event, Model, RateLimit, Usage},
    diff::PrDiff,
    github::PrComment,
    inbox::{self, Pr, RowReview, RowState},
    mcp::{self, Listener, Stream},
    repos,
    review::{self, RunInfo},
    spawn::Spawner,
    store::Store,
};

/// How long the agent may take to exit on its own once `finalize` succeeded.
const GRACE: Duration = Duration::from_secs(10);
/// Read from the base branch, in this order.
const GUIDANCE_FILES: [&str; 3] = ["CLAUDE.md", "REVIEW.md", "AGENTS.md"];
pub const LARGE_DIFF_LINES: u64 = 3000;

/// How a Run ended.
#[derive(Default)]
pub struct Outcome {
    pub finalized: bool,
    /// `STOP`, `TIMEOUT` or `EXIT` when the Run was cut short; 0 otherwise.
    pub halted: u8,
    /// The Run's timeout, for the message.
    pub timeout: Duration,
    pub error: Option<String>,
    pub usage: Option<Usage>,
    pub rate_limit: Option<RateLimit>,
}

/// Queues a Run of PR `pr` (its Review made on first use) and returns its id. A PR with a
/// Run already queued keeps that one, moved ahead when `manual`; one running is refused.
pub fn enqueue(conn: &Connection, pr: &str, model: &str, effort: Option<&str>, manual: bool, now: &str) -> Result<i64, String> {
    conn.execute("INSERT INTO reviews (pr_id) VALUES (?1) ON CONFLICT (pr_id) DO NOTHING", [pr]).map_err(err)?;
    let review: i64 = conn.query_row("SELECT id FROM reviews WHERE pr_id = ?1", [pr], |r| r.get(0)).map_err(err)?;
    let active = conn
        .query_row(
            "SELECT id, state FROM runs WHERE review_id = ?1 AND state IN ('queued', 'running')",
            [review],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(err)?;
    match active {
        Some((_, state)) if state == "running" => Err("this PR is being reviewed now".into()),
        Some((id, _)) => {
            if manual {
                conn.execute("UPDATE runs SET manual = 1, model = ?2, effort = ?3 WHERE id = ?1", params![id, model, effort])
                    .map_err(err)?;
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO runs (review_id, state, model, effort, queued_at, manual) VALUES (?1, 'queued', ?2, ?3, ?4, ?5)",
                params![review, model, effort, now, manual],
            )
            .map_err(err)?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// A queued Run as it starts: (review id, PR id, model alias, effort).
pub type Claimed = (i64, String, String, Option<String>);

/// Marks `run` (or, with None, the queue's next: manual first, then oldest) Running.
/// `manual_only` skips automatic Runs (auto-review paused). None when there is no such queued Run.
pub fn claim(conn: &Connection, run: Option<i64>, manual_only: bool, now: &str) -> Result<Option<(i64, Claimed)>, String> {
    let id = conn
        .query_row(
            "SELECT id FROM runs WHERE state = 'queued' AND (?1 IS NULL OR id = ?1) AND (?2 = 0 OR manual = 1)
             ORDER BY manual DESC, id LIMIT 1",
            params![run, manual_only],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(err)?;
    let Some(id) = id else { return Ok(None) };
    conn.execute("UPDATE runs SET state = 'running', started_at = ?2 WHERE id = ?1", params![id, now]).map_err(err)?;
    conn.query_row(
        "SELECT reviews.id, reviews.pr_id, runs.model, runs.effort FROM runs JOIN reviews ON reviews.id = runs.review_id
         WHERE runs.id = ?1",
        [id],
        |r| Ok(Some((id, (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))),
    )
    .map_err(err)
}

/// Takes a queued Run off the queue; nothing of it is kept.
pub fn cancel(conn: &Connection, run: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM runs WHERE id = ?1 AND state = 'queued'", [run]).map_err(err)? {
        0 => Err("that review is no longer queued".into()),
        _ => Ok(()),
    }
}

/// At launch: a Run left Running by the last session (a quit, a crash) is Interrupted. It
/// is never resumed.
pub fn recover(conn: &Connection, now: &str) -> Result<usize, String> {
    conn.execute(
        "UPDATE runs SET state = 'interrupted', ended_at = ?1, error = 'the app quit while it ran' WHERE state = 'running'",
        [now],
    )
    .map_err(err)
}

type RowRun = (i64, String, Option<String>, Option<String>, Option<i64>, Option<String>, Option<String>, bool);

/// What PR `pr`'s Inbox row shows: its queued or running Run, else its shown Review. Stale
/// compares the shown Run's heads with `polled`, the PR as the last poll saw it.
/// `paused_until`: when automatic Runs may start again, while the guard holds them.
pub fn row(conn: &Connection, pr: &str, polled: Option<&Pr>, paused_until: Option<i64>) -> Result<Option<RowReview>, String> {
    let pick = |states: &str, order: &str| -> Result<Option<RowRun>, String> {
        conn.query_row(
            &format!(
                "SELECT runs.id, runs.state, impact, impact_reason, merge_confidence, head_sha, parent_head_sha, manual FROM runs
                 JOIN reviews ON reviews.id = runs.review_id
                 WHERE reviews.pr_id = ?1 AND runs.state IN ({states}) ORDER BY {order} LIMIT 1"
            ),
            [pr],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()
        .map_err(err)
    };
    let active = pick("'queued', 'running'", "runs.id")?;
    let shown = pick("'complete', 'incomplete'", "runs.state = 'complete' DESC, runs.id DESC")?;
    let (impact, impact_reason, merge_confidence) =
        shown.as_ref().map_or((None, None, None), |s| (s.2.clone(), s.3.clone(), s.4));
    let incomplete = shown.as_ref().is_some_and(|s| s.1 == "incomplete");
    let must_fix = match &shown {
        // The Findings scope of `review::load_run`.
        Some((id, ..)) => conn
            .query_row(
                "SELECT count(*) FROM findings
                 WHERE (run_id = ?1 OR (manual = 1 AND review_id = (SELECT review_id FROM runs WHERE id = ?1)))
                 AND severity = 'must_fix' AND state = 'open' AND match_result IS NOT 'resolved'",
                [id],
                |r| r.get(0),
            )
            .map_err(err)?,
        None => 0,
    };
    let (mut stale, mut stale_parent) = (false, None);
    if let (Some(pr), Some((.., Some(head), saw_parent, _))) = (polled, &shown) {
        stale = pr.head_ref_oid != *head;
        if let (Some(saw), Some((_, ghost, now))) = (saw_parent, inbox::parent(pr)) {
            stale_parent = (saw != now).then_some(ghost.number);
        }
    }
    let (state, run, waiting_until) = match (active, shown) {
        (Some((run, state, ..)), _) if state == "running" => (RowState::Running, run, None),
        (Some((run, .., manual)), _) => (RowState::Queued, run, paused_until.filter(|_| !manual)),
        (None, Some((run, ..))) => (RowState::Reviewed, run, None),
        (None, None) => return Ok(None),
    };
    Ok(Some(RowReview {
        state,
        run,
        impact,
        impact_reason,
        merge_confidence,
        must_fix,
        incomplete,
        stale,
        stale_parent,
        waiting_until,
    }))
}

/// Why a Run was cut short, as the flag `drive` watches holds it (0: it wasn't).
pub const STOP: u8 = 1;
pub const TIMEOUT: u8 = 2;
pub const EXIT: u8 = 3;

/// What the Run diffs and reviews, recorded before the agent starts; the diff's Changes
/// become the Run's manifest.
pub struct Started<'a> {
    pub diff: &'a PrDiff,
    pub parent_head: Option<&'a str>,
    pub refs: &'a [String; 2],
    pub prompt_edited: bool,
    /// The bundled diagram skill's version; None only on Runs from before it was bundled.
    pub diagram_version: Option<&'a str>,
}

pub fn record_start(store: &mut Store, run: i64, s: &Started) -> Result<(), String> {
    let tx = store.conn_mut().transaction().map_err(err)?;
    tx.execute(
        "UPDATE runs SET head_sha = ?2, base_sha = ?3, parent_head_sha = ?4, head_ref = ?5, base_ref = ?6, prompt_edited = ?7,
                         diagram_version = ?8
         WHERE id = ?1",
        params![run, s.diff.head, s.diff.base, s.parent_head, s.refs[0], s.refs[1], s.prompt_edited, s.diagram_version],
    )
    .map_err(err)?;
    // Viewed marks belong to the head the user read; a Run of a new head starts the PR unviewed.
    tx.execute(
        "DELETE FROM viewed_marks WHERE head <> ?2
         AND pr_id = (SELECT pr_id FROM reviews JOIN runs ON runs.review_id = reviews.id WHERE runs.id = ?1)",
        params![run, s.diff.head],
    )
    .map_err(err)?;
    for (i, c) in s.diff.changes.iter().enumerate() {
        tx.execute(
            "INSERT INTO changes (run_id, id, position, file, old_start, new_start, additions, deletions)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![run, c.id, i as i64, c.file, c.old_start as i64, c.new_start as i64, c.additions as i64, c.deletions as i64],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}

/// Ends the Run: Complete when it finalized; Interrupted by the timeout or the app quitting;
/// else Incomplete (stopped, failed, or the agent quit early). What it submitted is kept.
/// A Run no longer Running (a later launch recovered it) is left as it is.
pub fn finish(conn: &Connection, run: i64, out: &Outcome, now: &str) -> Result<(), String> {
    let error = match (&out.error, &out.usage) {
        _ if out.finalized => None,
        _ if out.halted == STOP => Some("Stopped".into()),
        _ if out.halted == TIMEOUT => Some(format!("timed out after {} min", out.timeout.as_secs_f64() / 60.0)),
        _ if out.halted == EXIT => Some("the app quit while it ran".into()),
        (Some(e), _) => Some(e.clone()),
        (None, Some(u)) if u.is_error => Some(format!("the agent stopped with an error ({})", u.subtype)),
        _ => Some("the agent ended without finalizing the Review".into()),
    };
    let tokens = out.usage.as_ref().map(|u| serde_json::to_string(&u.tokens).unwrap_or_default());
    let rate_limit = out.rate_limit.as_ref().map(|r| serde_json::to_string(r).unwrap_or_default());
    let state = match out.halted {
        _ if out.finalized => "complete",
        TIMEOUT | EXIT => "interrupted",
        _ => "incomplete",
    };
    let ended = conn
        .execute(
            "UPDATE runs SET state = ?2, ended_at = ?3, error = ?4, usage = ?5, cost_estimate_usd = ?6,
                             rate_limit = coalesce(?7, rate_limit)
             WHERE id = ?1 AND state = 'running'",
            params![run, state, now, error, tokens, out.usage.as_ref().map(|u| u.estimated_cost_usd), rate_limit],
        )
        .map_err(err)?;
    if ended == 0 {
        return Ok(());
    }
    review::carry_over(conn, run)?;
    if let Some(e) = &error {
        conn.execute("INSERT INTO run_events (run_id, at, phase, error) VALUES (?1, ?2, 'ended', ?3)", params![run, now, e])
            .map_err(err)?;
    }
    Ok(())
}

/// The prompt, model and effort the agent is about to get.
pub fn set_prompt(conn: &Connection, run: i64, prompt: &str, model: &Model, effort: Option<&str>) -> Result<(), String> {
    conn.execute(
        "UPDATE runs SET prompt = ?2, model_id = ?3, effort = ?4, model_name = ?5 WHERE id = ?1",
        params![run, prompt, model.resolved_model, effort, model.name()],
    )
        .map(drop)
        .map_err(err)
}

/// The repo's guidance files as they are on the base branch (`base_ref`), each under a
/// `### <path>` heading; `@import`s are left as written. Empty when there are none.
pub fn guidance(spawner: &Spawner, worktree: &Path, base_ref: &str, token: &str) -> String {
    let mut out = String::new();
    for file in GUIDANCE_FILES {
        let listed = repos::git(spawner, worktree, &["ls-tree", "--name-only", base_ref, "--", file], None);
        if listed.is_ok_and(|l| l.trim() == file)
            && let Ok(text) = repos::git(spawner, worktree, &["cat-file", "blob", &format!("{base_ref}:{file}")], Some(token))
        {
            out.push_str(&format!("### {file}\n\n{}\n\n", text.trim_end()));
        }
    }
    out
}

/// The Change manifest as the prompt lists it: one Change per line, ID first.
pub fn manifest(diff: &PrDiff) -> String {
    diff.changes
        .iter()
        .map(|c| format!("{} {} @@ -{},{} +{},{} @@\n", c.id, c.file, c.old_start, c.deletions, c.new_start, c.additions))
        .collect()
}

/// The prompt's variables (see the prompt variables reference).
pub struct Inputs<'a> {
    pub repo: &'a str,
    pub number: u64,
    pub title: &'a str,
    pub body: &'a str,
    pub base_ref: &'a str,
    pub head_ref: &'a str,
    pub comments: &'a [PrComment],
    pub guidance: &'a str,
    pub diff: &'a PrDiff,
    pub large_diff_lines: u64,
    /// On a re-run, the earlier Findings to mark.
    pub prior: &'a [review::Finding],
}

pub fn vars(i: &Inputs) -> Value {
    let changed = i.diff.additions + i.diff.deletions;
    let large = changed > i.large_diff_lines;
    json!({
        "repo": i.repo, "pr_number": i.number, "pr_title": i.title, "head_sha": i.diff.head,
        "repo_guidance": i.guidance, "base_ref": i.base_ref, "head_ref": i.head_ref, "pr_body": i.body,
        "existing_comments": i.comments, "change_manifest": manifest(i.diff), "is_large_diff": large,
        "changed_lines": changed, "diff": if large { "" } else { i.diff.patch.as_str() },
        "prior_findings": i.prior.iter().map(prior_var).collect::<Vec<_>>(),
    })
}

fn prior_var(f: &review::Finding) -> Value {
    let a = &f.anchor;
    let mut location = a.file.clone();
    if let (Some(start), Some(end)) = (a.start_line, a.end_line) {
        location += &if start == end { format!(":{start}") } else { format!(":{start}-{end}") };
    }
    if a.side.as_deref() == Some("old") {
        location += " (old side)";
    }
    json!({ "id": format!("f{}", f.id), "kind": f.kind, "severity": f.severity, "category": f.category,
            "location": location, "title": f.title, "why": f.why })
}

/// The local socket for one Run's ReviewServer.
pub fn socket(data_dir: &Path, run: i64) -> Result<(Listener, PathBuf), String> {
    mcp::listen(data_dir, &format!("run-{run}"))
}

/// Starts the agent with the Run recipe and serves its tool calls until it exits. Once
/// `finalize` succeeds the agent gets `GRACE` to exit, then its process group is killed.
#[allow(clippy::too_many_arguments)]
pub fn drive(
    store: &Mutex<Store>,
    spawner: &std::sync::Arc<Spawner>,
    models: &[Model],
    spec: AgentSpec,
    listener: Listener,
    socket: &Path,
    info: &RunInfo,
    now: &(dyn Fn() -> String + Sync),
    halt: &AtomicU8,
    deadline: Instant,
    out: &mut Outcome,
) {
    let finalized = Mutex::new(None::<Instant>);
    let client = Mutex::new(None::<Stream>);
    thread::scope(|s| {
        let server = s.spawn(|| {
            if let Ok(stream) = listener.accept() {
                *client.lock().unwrap() = stream.try_clone().ok();
                review::serve(stream, store, info, &finalized, now);
                // Closing every handle lets the relay see the end and exit.
                client.lock().unwrap().take();
            }
        });
        let started = match halt.load(Ordering::SeqCst) {
            // Recorded first, so it heads the timeline before any tool call the server logs.
            0 => {
                review::record(store.lock().unwrap().conn(), info.run_id, &now(), "started", None, None);
                agent::start(spawner, models, spec)
            }
            _ => Err("cut short before the agent started".into()),
        };
        match started {
            Err(e) => out.error = Some(e),
            Ok(agent) => {
                let mut killed = false;
                loop {
                    match agent.events().recv_timeout(Duration::from_millis(200)) {
                        Ok(Event::Result(u)) => out.usage = Some(u),
                        Ok(Event::RateLimit(r)) => out.rate_limit = Some(r),
                        Ok(Event::Other(v)) => record_tools(store, info.run_id, &v, now),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if Instant::now() >= deadline {
                        let _ = halt.compare_exchange(0, TIMEOUT, Ordering::SeqCst, Ordering::SeqCst);
                    }
                    let graced = finalized.lock().unwrap().is_some_and(|t| t.elapsed() >= GRACE);
                    if (graced || halt.load(Ordering::SeqCst) != 0) && !killed {
                        if graced {
                            spawner.log(&format!("run {}: agent still up {GRACE:?} after finalize; killed", info.run_id));
                        }
                        agent.kill();
                        killed = true;
                    }
                }
                agent.close();
            }
        }
        // The agent is gone: end the server whether or not it ever connected.
        if let Some(c) = client.lock().unwrap().take() {
            mcp::hang_up(&c);
        }
        // Wakes an accept still waiting; dropped at once, so the server sees the end.
        let _ = mcp::connect(socket);
        let _ = server.join();
    });
    out.finalized = finalized.lock().unwrap().is_some();
    mcp::unlisten(socket);
}

/// Puts the agent's own tool calls (reads and searches) on the timeline. Calls to the
/// review tools are recorded by the server, with their outcome.
fn record_tools(store: &Mutex<Store>, run: i64, line: &Value, now: &(dyn Fn() -> String + Sync)) {
    if line["type"] != "assistant" {
        return;
    }
    let blocks = line["message"]["content"].as_array().into_iter().flatten();
    for b in blocks.filter(|b| b["type"] == "tool_use") {
        let Some(name) = b["name"].as_str().filter(|n| !n.starts_with("mcp__")) else { continue };
        let input = &b["input"];
        let detail = ["file_path", "pattern", "path"].iter().find_map(|k| input[k].as_str());
        review::record(store.lock().unwrap().conn(), run, &now(), "tool", Some(name), detail);
    }
}

/// The model the CLI offers as `alias`. An alias it no longer offers falls back to
/// `default`, with the warning to show.
pub fn resolve<'a>(models: &'a [Model], alias: &str) -> Result<(&'a Model, Option<String>), String> {
    if let Some(m) = models.iter().find(|m| m.value == alias) {
        return Ok((m, None));
    }
    let fallback = models.iter().find(|m| m.value == "default").ok_or_else(|| format!("claude has no model {alias:?}"))?;
    Ok((fallback, Some(format!("The model {alias:?} is no longer offered; used the default model instead."))))
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}
