//! Chat: Threads about a Review, what was said in them, and the ChatServer whose read tools
//! let a Thread's agent look at the Review. The sessions themselves are driven by `App`.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use interprocess::{TryClone, local_socket::traits::ListenerExt as _};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    agent::{Tokens, Usage},
    diff,
    mcp::{self, Listener, Stream, Tool},
    findings::{self, FindingEdit, NewFinding},
    review::{self, Anchor, Finding, Review},
    spawn::Spawner,
    store::Store,
};

/// What the Chat tab says on a PR that has no Review yet.
pub const NO_REVIEW: &str = "Generate a review to chat about it";

/// A Thread as the Chat tab lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Thread {
    pub id: i64,
    /// `pr`, `finding`, `section`, `change` or `range`.
    pub kind: String,
    /// The item within the Review; None for the PR Thread.
    pub item: Option<String>,
    /// The alias asked for, and the exact model once the session started.
    pub model: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    /// Summed over its turns.
    pub tokens: Option<Tokens>,
    /// The CLI's list-price estimate, not a bill.
    pub cost_estimate_usd: Option<f64>,
    /// The session has started (a model change then resumes it on the new model).
    pub started: bool,
    /// A reply is being written now.
    pub running: bool,
    /// What the Thread list calls it: `PR`, the Finding's or Section's title, `file:lines`.
    pub label: String,
    /// The Run version a Section, Change or range Thread belongs to; None for the PR and
    /// Finding Threads.
    pub run: Option<i64>,
    /// That version is no longer the one shown: listed under "Earlier version".
    pub earlier: bool,
    /// A later Run found the Thread's Finding fixed.
    pub resolved: bool,
    /// Commits pushed since the Thread started ("Stale · N new commits"); 0 when current.
    pub new_commits: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub id: i64,
    /// `user`, `assistant`, `tool` (a tool call: `text` is the tool's name) or `note`
    /// (said by the app).
    pub role: String,
    pub text: String,
    /// A tool call's arguments.
    pub input: Option<Value>,
}

/// Makes `pr`'s PR Thread if it has none, on the chat default model. Refused without a Review.
pub fn ensure_pr_thread(conn: &Connection, pr: &str, model: &str, effort: Option<&str>, now: &str) -> Result<(), String> {
    review::load(conn, pr)?.ok_or(NO_REVIEW)?;
    conn.execute(
        "INSERT INTO threads (review_id, item_kind, model, effort, created_at)
         SELECT id, 'pr', ?2, ?3, ?4 FROM reviews WHERE pr_id = ?1
         ON CONFLICT DO NOTHING",
        params![pr, model, effort, now],
    )
    .map(drop)
    .map_err(err)
}

const COLUMNS: &str =
    "threads.id, item_kind, item_ref, model, model_id, effort, usage, cost_estimate_usd, prompt IS NOT NULL, threads.run_id";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Thread> {
    Ok(Thread {
        id: r.get(0)?,
        kind: r.get(1)?,
        item: r.get(2)?,
        model: r.get(3)?,
        model_id: r.get(4)?,
        effort: r.get(5)?,
        tokens: r.get::<_, Option<String>>(6)?.and_then(|j| serde_json::from_str(&j).ok()),
        cost_estimate_usd: r.get(7)?,
        started: r.get(8)?,
        running: false,
        label: String::new(),
        run: r.get(9)?,
        earlier: false,
        resolved: false,
        new_commits: 0,
    })
}

/// `pr`'s Threads, the PR Thread first, then oldest first.
pub fn list(conn: &Connection, pr: &str) -> Result<Vec<Thread>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM threads JOIN reviews ON reviews.id = threads.review_id
             WHERE reviews.pr_id = ?1 ORDER BY item_kind != 'pr', threads.id"
        ))
        .map_err(err)?;
    let mut threads: Vec<Thread> = stmt.query_map([pr], row).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let shown = review::load(conn, pr)?.map(|r| r.run.id);
    for t in &mut threads {
        describe(conn, t, shown)?;
    }
    Ok(threads)
}

/// Thread `id` and its PR's node id.
pub fn get(conn: &Connection, id: i64) -> Result<(Thread, String), String> {
    let (mut t, pr): (Thread, String) = conn
        .query_row(
            &format!("SELECT {COLUMNS}, reviews.pr_id FROM threads JOIN reviews ON reviews.id = threads.review_id WHERE threads.id = ?1"),
            [id],
            |r| Ok((row(r)?, r.get(10)?)),
        )
        .optional()
        .map_err(err)?
        .ok_or("that Thread is gone")?;
    describe(conn, &mut t, review::load(conn, &pr)?.map(|r| r.run.id))?;
    Ok((t, pr))
}

/// Fills in the Thread's label and badges. A Finding Thread follows its Finding to the
/// latest copy a re-run made of it, so `item` names the Finding the workspace shows.
fn describe(conn: &Connection, t: &mut Thread, shown: Option<i64>) -> Result<(), String> {
    t.earlier = t.run.is_some() && t.run != shown;
    let item = t.item.clone().unwrap_or_default();
    t.label = match t.kind.as_str() {
        "pr" => "PR".into(),
        "finding" => {
            let mut id: i64 = item.parse().map_err(|_| "that Thread's Finding is gone")?;
            while let Some(next) = conn
                .query_row(
                    "SELECT findings.id FROM findings JOIN runs ON runs.id = findings.run_id
                     WHERE prior_finding_id = ?1 AND runs.state IN ('complete', 'incomplete') ORDER BY findings.id DESC LIMIT 1",
                    [id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?
            {
                id = next;
            }
            let (title, result): (String, Option<String>) = conn
                .query_row("SELECT title, match_result FROM findings WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(err)?
                .unwrap_or_else(|| ("A removed Finding".into(), None));
            t.item = Some(id.to_string());
            t.resolved = result.as_deref() == Some("resolved");
            title
        }
        "section" => conn
            .query_row("SELECT title FROM sections WHERE run_id = ?1 AND key = ?2", params![t.run, item], |r| r.get(0))
            .optional()
            .map_err(err)?
            .unwrap_or(item),
        "change" => conn
            .query_row(
                "SELECT file, new_start, new_start + max(additions, 1) - 1 FROM changes WHERE run_id = ?1 AND id = ?2",
                params![t.run, item],
                |r| Ok(format!("{}:{}-{}", r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
            )
            .optional()
            .map_err(err)?
            .unwrap_or(item),
        _ => item,
    };
    Ok(())
}

/// Opens the Thread about one item of `review` (the Review the workspace shows): `finding`
/// (its id), `section` (s1…), `change` (its ID) or `range` (`file:start-end`, with ` (old)`
/// for removed lines). Asking again reopens the item's Thread; a range always starts a new one.
/// Returns the Thread's id.
pub fn ask(conn: &Connection, review: &Review, kind: &str, item: &str, model: &str, effort: Option<&str>, now: &str) -> Result<i64, String> {
    let review_id: i64 = conn.query_row("SELECT id FROM reviews WHERE pr_id = ?1", [&review.pr], |r| r.get(0)).map_err(err)?;
    let existing = |item: &str, run: Option<i64>| -> Result<Option<i64>, String> {
        conn.query_row(
            "SELECT id FROM threads WHERE review_id = ?1 AND item_kind = ?2 AND item_ref = ?3 AND run_id IS ?4",
            params![review_id, kind, item, run],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)
    };
    let changes = || review.sections.iter().flat_map(|s| &s.changes).chain(&review.unexplained);
    let run = match kind {
        "finding" => {
            let f = review.findings.iter().find(|f| f.id.to_string() == item);
            let mut id = f.ok_or_else(|| format!("{item} is not a Finding of this Review."))?.id;
            // The Finding's Thread may hang off an earlier copy of it.
            loop {
                if let Some(thread) = existing(&id.to_string(), None)? {
                    return Ok(thread);
                }
                match conn.query_row("SELECT prior_finding_id FROM findings WHERE id = ?1", [id], |r| r.get(0)).map_err(err)? {
                    Some(prior) => id = prior,
                    None => break None,
                }
            }
        }
        "section" if review.sections.iter().any(|s| s.id == item) => Some(review.run.id),
        "change" if changes().any(|c| c.id == item) => Some(review.run.id),
        "section" | "change" => return Err(format!("{item} is not a {kind} of this Review.")),
        "range" => {
            let (file, ..) = range(item).ok_or_else(|| format!("{item} is not file:start-end."))?;
            if !changes().any(|c| c.file == file) {
                return Err(format!("{file} is not in this Review's diff."));
            }
            Some(review.run.id)
        }
        _ => return Err("Ask works on a Finding, a Section, a Change or a diff range.".into()),
    };
    if kind != "range"
        && let Some(thread) = existing(item, run)?
    {
        return Ok(thread);
    }
    conn.execute(
        "INSERT INTO threads (review_id, item_kind, item_ref, run_id, model, effort, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![review_id, kind, item, run, model, effort, now],
    )
    .map_err(err)?;
    Ok(conn.last_insert_rowid())
}

/// The chat prompt's item variables for Thread `t` of `pr`: `item_kind`, `item`,
/// `section_explanation` and `item_changes`. `diff` rebuilds a Run's diff from its own commits.
pub fn item_vars(conn: &Connection, pr: &str, t: &Thread, diff: &dyn Fn(&review::Run) -> Result<diff::PrDiff, String>) -> Result<Value, String> {
    let gone = || format!("This Thread's {} is no longer in the Review.", t.kind);
    let item = t.item.as_deref().unwrap_or_default();
    // A Finding is read from the Run that made its latest copy; everything else from its Thread's Run.
    let run = match t.kind.as_str() {
        "pr" => return Ok(json!({ "item_kind": "pr" })),
        "finding" => conn.query_row("SELECT run_id FROM findings WHERE id = ?1", [item], |r| r.get(0)).optional().map_err(err)?.flatten(),
        _ => t.run,
    };
    let review = match run {
        Some(run) => review::load_run(conn, pr, run)?,
        None => review::load(conn, pr)?,
    }
    .ok_or_else(gone)?;
    let section_of_change = |id: &str| review.sections.iter().find(|s| s.changes.iter().any(|c| c.id == id));
    // The rendered item, its Section, and which of the Run's Changes it covers.
    type Pick = Box<dyn Fn(&diff::Change) -> bool>;
    let (text, section, wanted): (String, Option<&review::Section>, Pick) = match t.kind.as_str() {
        "finding" => {
            let f = review.findings.iter().find(|f| f.id.to_string() == item).ok_or_else(gone)?;
            let a = f.anchor.clone();
            let lines = match (a.start_line, a.end_line) {
                (Some(s), Some(e)) => format!("{}:{s}-{e}{}", a.file, if a.side.as_deref() == Some("old") { " (old)" } else { "" }),
                _ => format!("{} (whole file)", a.file),
            };
            let mut text = format!(
                "**f{}** · {} · {} · {} · confidence {} · {}\n\n### {}\n\nAt {lines}\n\n{}\n\nEvidence:\n\n{}",
                f.id, f.kind, f.severity.as_deref().unwrap_or("-"), f.category, f.confidence, f.state, f.title, f.why, f.evidence
            );
            if let Some(code) = &f.proposed_code {
                text += &format!("\n\nProposed code:\n\n{code}");
            }
            let section = f.section.as_deref().and_then(|k| review.sections.iter().find(|s| s.id == k));
            let side = a.side.clone().unwrap_or_default();
            (text, section, Box::new(move |c| c.file == a.file && (a.start_line.is_none() || overlaps(c, &side, a.start_line.unwrap_or(0), a.end_line.unwrap_or(0)))))
        }
        "section" => {
            let s = review.sections.iter().find(|s| s.id == item).ok_or_else(gone)?;
            let impact = s.impact.as_deref().map(|i| format!(" · Impact {i}: {}", s.impact_reason.as_deref().unwrap_or_default()));
            let text = format!("**{}** ({}){}\n\n{}", s.title, s.kind, impact.unwrap_or_default(), s.explanation);
            let ids: Vec<String> = s.changes.iter().map(|c| c.id.clone()).collect();
            (text, None, Box::new(move |c| ids.contains(&c.id)))
        }
        "change" => {
            let section = section_of_change(item);
            let note = section.and_then(|s| s.changes.iter().find(|c| c.id == item)).or_else(|| review.unexplained.iter().find(|c| c.id == item));
            let note = note.ok_or_else(gone)?;
            let text = format!("{} · {}:{}\n\n{}", note.id, note.file, note.new_start, note.note.as_deref().unwrap_or_default());
            let id = item.to_owned();
            (text, section, Box::new(move |c| c.id == id))
        }
        _ => {
            let (file, side, start, end) = range(item).ok_or_else(gone)?;
            let (file, side) = (file.to_owned(), side.to_owned());
            (item.to_owned(), None, Box::new(move |c| c.file == file && overlaps(c, &side, start, end)))
        }
    };
    let changes: Vec<diff::Change> = diff(&review.run)?.changes.into_iter().filter(|c| wanted(c)).collect();
    // A range's Section: the one all its Changes sit in, none when it spans several.
    let section = match t.kind.as_str() {
        "range" => {
            let mut keys = changes.iter().map(|c| section_of_change(&c.id).map(|s| &s.id));
            let first = keys.next().flatten();
            first.filter(|f| keys.all(|k| k == Some(f))).and_then(|k| review.sections.iter().find(|s| &s.id == k))
        }
        _ => section,
    };
    Ok(json!({
        "item_kind": t.kind,
        "item": text,
        "section_explanation": section.map(|s| s.explanation.clone()).unwrap_or_default(),
        "item_changes": changes.iter().map(change_text).collect::<Vec<_>>().join("\n\n"),
    }))
}

/// Whether Change `c` touches lines `start..=end` on `side` (`old` or `new`). A Change with no
/// lines on that side counts as the one line where it sits.
fn overlaps(c: &diff::Change, side: &str, start: i64, end: i64) -> bool {
    let (first, n) = if side == "old" { (c.old_start, c.deletions) } else { (c.new_start, c.additions) };
    let (first, last) = (first as i64, (first + n.max(1) - 1) as i64);
    first <= end && start <= last
}

fn change_text(c: &diff::Change) -> String {
    format!("{} {} @@ -{},{} +{},{} @@\n{}", c.id, c.file, c.old_start, c.deletions, c.new_start, c.additions, c.text)
}

/// A range item's file, side (`new` or `old`) and lines.
fn range(item: &str) -> Option<(&str, &str, i64, i64)> {
    let (item, side) = match item.strip_suffix(" (old)") {
        Some(i) => (i, "old"),
        None => (item, "new"),
    };
    let (file, lines) = item.rsplit_once(':')?;
    let (start, end) = lines.split_once('-').unwrap_or((lines, lines));
    let (start, end) = (start.parse().ok()?, end.parse().ok()?);
    (!file.is_empty() && 1 <= start && start <= end).then_some((file, side, start, end))
}

/// Picks the Thread's model; only before its session starts.
pub fn set_model(conn: &Connection, id: i64, model: &str, effort: Option<&str>) -> Result<(), String> {
    match conn.execute("UPDATE threads SET model = ?2, effort = ?3 WHERE id = ?1", params![id, model, effort]).map_err(err)? {
        0 => Err(format!("There is no Thread {id}.")),
        _ => Ok(()),
    }
}

/// Records the exact model and effort a relaunched session runs on.
pub fn relaunched(conn: &Connection, id: i64, model_id: &str, effort: Option<&str>) -> Result<(), String> {
    conn.execute("UPDATE threads SET model_id = ?2, effort = ?3 WHERE id = ?1", params![id, model_id, effort])
        .map(drop)
        .map_err(err)
}

/// Records how the Thread's session started.
pub fn started(conn: &Connection, id: i64, prompt: &str, model_id: &str, effort: Option<&str>, head: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE threads SET prompt = ?2, model_id = ?3, effort = ?4, start_head_sha = ?5, head_sha = ?5 WHERE id = ?1",
        params![id, prompt, model_id, effort, head],
    )
    .map(drop)
    .map_err(err)
}

/// Adds a turn's usage to the Thread's totals and keeps its session id. Token counts are the
/// turn's own; `total_cost_usd` is the session's running total (kept across `--resume`, reset
/// by a new session), so only its growth since the last turn is added.
pub fn add_usage(conn: &Connection, id: i64, u: &Usage) -> Result<(), String> {
    let (thread, _) = get(conn, id)?;
    let t = thread.tokens.unwrap_or_default();
    let tokens = Tokens {
        input_tokens: t.input_tokens + u.tokens.input_tokens,
        output_tokens: t.output_tokens + u.tokens.output_tokens,
        cache_creation_input_tokens: t.cache_creation_input_tokens + u.tokens.cache_creation_input_tokens,
        cache_read_input_tokens: t.cache_read_input_tokens + u.tokens.cache_read_input_tokens,
    };
    let tokens = serde_json::to_string(&tokens).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE threads SET usage = ?2,
            cost_estimate_usd = coalesce(cost_estimate_usd, 0)
                + max(0, ?3 - iif(session_id IS ?4, coalesce(session_cost_usd, 0), 0)),
            session_cost_usd = ?3, session_id = coalesce(nullif(?4, ''), session_id)
         WHERE id = ?1",
        params![id, tokens, u.estimated_cost_usd, u.session_id],
    )
    .map(drop)
    .map_err(err)
}

/// What a relaunch needs: the CLI session to resume, the rendered chat prompt the Thread
/// started with, and the worktree heads it started on and was last told about.
pub struct Kept {
    pub session_id: Option<String>,
    pub prompt: Option<String>,
    pub start_head: Option<String>,
    pub head: Option<String>,
}

pub fn kept(conn: &Connection, id: i64) -> Result<Kept, String> {
    conn.query_row("SELECT session_id, prompt, start_head_sha, head_sha FROM threads WHERE id = ?1", [id], |r| {
        Ok(Kept { session_id: r.get(0)?, prompt: r.get(1)?, start_head: r.get(2)?, head: r.get(3)? })
    })
    .optional()
    .map_err(err)?
    .ok_or_else(|| "that Thread is gone".into())
}

/// Records that the session was told the worktree is at `head`.
pub fn set_head(conn: &Connection, id: i64, head: &str) -> Result<(), String> {
    conn.execute("UPDATE threads SET head_sha = ?2 WHERE id = ?1", params![id, head]).map(drop).map_err(err)
}

/// Deletes Thread `id` with its messages and Proposals; what an applied Proposal changed stays.
pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM threads WHERE id = ?1", [id]).map(drop).map_err(err)
}

/// The CLI session ids of PR `pr`'s Threads.
pub fn session_ids(conn: &Connection, pr: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id FROM threads JOIN reviews ON reviews.id = threads.review_id
             WHERE reviews.pr_id = ?1 AND session_id IS NOT NULL",
        )
        .map_err(err)?;
    stmt.query_map([pr], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)
}

/// The first message of a session started afresh because the kept one could not be resumed:
/// the chat prompt, what was said so far, then the new message.
pub fn restored_prompt(prompt: &str, earlier: &[Message], text: &str) -> String {
    let log: Vec<String> = earlier
        .iter()
        .filter_map(|m| match m.role.as_str() {
            "user" => Some(format!("User: {}", m.text)),
            "assistant" => Some(format!("You: {}", m.text)),
            _ => None,
        })
        .collect();
    format!(
        "{prompt}\n---\n\nThis conversation was restored: the earlier session could not be resumed. \
         What was said so far:\n\n{}\n---\n\n{text}",
        log.join("\n\n")
    )
}

/// The `claude` command that continues session `id` on its own branch, run from the worktree
/// where it was kept (the CLI keeps sessions per folder).
pub fn terminal_command(worktree: &Path, id: &str) -> String {
    let sh = crate::launch::Shell::HOST;
    sh.cd_then(worktree, &format!("claude --resume {} --fork-session", sh.quote(id)))
}

/// Where the CLI keeps session `id` started in `cwd`: `~/.claude/projects/<cwd with every
/// character but ASCII letters and digits made '-'>/<id>.jsonl`, plus a folder of that name.
pub fn session_files(home: &Path, cwd: &Path, id: &str) -> [PathBuf; 2] {
    let dir: String = cwd.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let dir = home.join(".claude/projects").join(dir);
    [dir.join(format!("{id}.jsonl")), dir.join(id)]
}

pub fn messages(conn: &Connection, thread: i64) -> Result<Vec<Message>, String> {
    let mut stmt = conn.prepare("SELECT id, role, text, input FROM messages WHERE thread_id = ?1 ORDER BY id").map_err(err)?;
    stmt.query_map([thread], |r| {
        Ok(Message {
            id: r.get(0)?,
            role: r.get(1)?,
            text: r.get(2)?,
            input: r.get::<_, Option<String>>(3)?.and_then(|j| serde_json::from_str(&j).ok()),
        })
    })
    .map_err(err)?
    .collect::<Result<_, _>>()
    .map_err(err)
}

pub fn add_message(conn: &Connection, thread: i64, role: &str, text: &str, input: Option<&Value>, now: &str) -> Result<Message, String> {
    conn.execute(
        "INSERT INTO messages (thread_id, role, text, input, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![thread, role, text, input.map(Value::to_string), now],
    )
    .map_err(err)?;
    Ok(Message { id: conn.last_insert_rowid(), role: role.into(), text: text.into(), input: input.cloned() })
}

/// The messages one stream-json line adds to a Thread: an assistant line's text and tool
/// calls (as (role, text, input)). Everything else shows nothing.
pub fn said(line: &Value) -> Vec<(&'static str, String, Option<Value>)> {
    if line["type"] != "assistant" {
        return Vec::new();
    }
    let blocks = line["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    blocks
        .iter()
        .filter_map(|b| match b["type"].as_str()? {
            "text" => Some(("assistant", b["text"].as_str()?.to_owned(), None)).filter(|m| !m.1.trim().is_empty()),
            "tool_use" => Some(("tool", b["name"].as_str()?.to_owned(), Some(b["input"].clone()))),
            _ => None,
        })
        .collect()
}

/// What the ChatServer knows about the Thread it serves.
pub struct ThreadInfo {
    /// Its Proposals are filed under it.
    pub thread_id: i64,
    /// The PR's node id: tools read its Review as the workspace shows it.
    pub pr: String,
    pub spawner: Arc<Spawner>,
    pub worktree: PathBuf,
    pub token: String,
}

/// A Thread's ChatServer: serves the agent's MCP connections on its socket until dropped.
pub struct Server {
    socket: PathBuf,
    closed: Arc<AtomicBool>,
    client: Arc<Mutex<Option<Stream>>>,
}

impl Server {
    pub fn listen(listener: Listener, socket: PathBuf, store: Arc<Mutex<Store>>, info: ThreadInfo) -> Server {
        let (closed, client) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None::<Stream>)));
        let (stop, current) = (closed.clone(), client.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                *current.lock().unwrap() = stream.try_clone().ok();
                mcp::serve(stream, "chat", TOOLS, |tool, args| (tool.call)(store.lock().unwrap().conn(), &info, args));
            }
        });
        Server { socket, closed, client }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(c) = self.client.lock().unwrap().take() {
            mcp::hang_up(&c);
        }
        // Wakes the accept loop so it sees `closed`.
        let _ = mcp::connect(&self.socket);
        mcp::unlisten(&self.socket);
    }
}

/// The ChatServer's tools: reading the Review. Add a tool by adding an entry.
pub const TOOLS: &[Tool<ThreadInfo>] = &[
    Tool {
        name: "list_findings",
        description: "List the Review's Findings (open and ignored) with their ID, kind, severity, category, \
            confidence, title, state and anchor.",
        schema: || json!({ "type": "object", "properties": {} }),
        call: list_findings,
    },
    Tool {
        name: "get_finding",
        description: "Return one Finding in full: why it was flagged, its evidence and any proposed code.",
        schema: || {
            json!({ "type": "object", "required": ["finding_id"], "properties": {
                "finding_id": { "type": "string", "description": "A Finding ID such as f12, from list_findings." }
            } })
        },
        call: get_finding,
    },
    Tool {
        name: "get_section",
        description: "Return one Section of the Review: its title, kind, explanation, Impact and its Changes with \
            their notes.",
        schema: || {
            json!({ "type": "object", "required": ["section_id"], "properties": {
                "section_id": { "type": "string", "description": "A Section ID such as s1." }
            } })
        },
        call: get_section,
    },
    Tool {
        name: "get_change",
        description: "Return one Change's diff lines by its ID, as the Review saw them.",
        schema: || {
            json!({ "type": "object", "required": ["change_id"], "properties": {
                "change_id": { "type": "string", "description": "A Change ID, as get_section lists them." }
            } })
        },
        call: get_change,
    },
    Tool {
        name: "propose_finding_edit",
        description: "Propose changing a Finding: give only the fields to change. The person sees a card and \
            Applies or Discards it; nothing changes until they Apply.",
        schema: || {
            json!({ "type": "object", "required": ["finding_id"], "properties": {
                "finding_id": { "type": "string", "description": "A Finding ID such as f12, from list_findings." },
                "kind": { "enum": ["problem", "improvement"] },
                "severity": { "enum": ["must_fix", "should_fix", null], "description": "Problems only; null for an improvement." },
                "category": { "enum": review::CATEGORIES },
                "confidence": { "type": "number", "minimum": 0, "maximum": 1 },
                "title": { "type": "string" },
                "why": { "type": "string" },
                "proposed_code": { "type": "string", "description": "Code that fixes it." },
                "anchor": anchor_schema(),
            } })
        },
        call: propose_finding_edit,
    },
    Tool {
        name: "propose_finding",
        description: "Propose adding a Finding the Review missed. The person Applies or Discards it.",
        schema: || {
            json!({ "type": "object", "required": ["kind", "category", "title", "why", "anchor"], "properties": {
                "kind": { "enum": ["problem", "improvement"] },
                "severity": { "enum": ["must_fix", "should_fix"], "description": "Problems only." },
                "category": { "enum": review::CATEGORIES },
                "title": { "type": "string" },
                "why": { "type": "string" },
                "evidence": { "type": "string" },
                "proposed_code": { "type": "string" },
                "anchor": anchor_schema(),
            } })
        },
        call: propose_finding,
    },
    Tool {
        name: "propose_ignore",
        description: "Propose ignoring a Finding that is wrong or not worth acting on, with the reason. The person \
            Applies or Discards it.",
        schema: || {
            json!({ "type": "object", "required": ["finding_id", "reason"], "properties": {
                "finding_id": { "type": "string", "description": "A Finding ID such as f12, from list_findings." },
                "reason": { "type": "string", "description": "Why it should be ignored; kept on the Finding." },
            } })
        },
        call: propose_ignore,
    },
];

fn anchor_schema() -> Value {
    json!({ "type": "object", "required": ["file"], "description": "A line range on one side of the diff, or the whole file without side and lines.",
        "properties": { "file": { "type": "string" }, "side": { "enum": ["old", "new"] },
            "start_line": { "type": "integer" }, "end_line": { "type": "integer" } } })
}

fn shown(conn: &Connection, info: &ThreadInfo) -> Result<Review, String> {
    pr_review(conn, &info.pr)
}

fn arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| format!("`{key}` is required."))
}

fn finding_json(f: &review::Finding, full: bool) -> Value {
    let mut v = json!({
        "id": format!("f{}", f.id), "kind": f.kind, "severity": f.severity, "category": f.category,
        "confidence": f.confidence, "title": f.title, "state": f.state, "anchor": f.anchor, "section": f.section,
    });
    if full {
        v["why"] = f.why.clone().into();
        v["evidence"] = f.evidence.clone().into();
        v["proposed_code"] = f.proposed_code.clone().into();
        v["pre_existing"] = f.pre_existing.into();
    }
    v
}

fn list_findings(conn: &Connection, info: &ThreadInfo, _: &Value) -> Result<String, String> {
    let review = shown(conn, info)?;
    Ok(Value::Array(review.findings.iter().map(|f| finding_json(f, false)).collect()).to_string())
}

fn get_finding(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let id = arg(args, "finding_id")?;
    let review = shown(conn, info)?;
    review
        .findings
        .iter()
        .find(|f| format!("f{}", f.id) == id)
        .map(|f| finding_json(f, true).to_string())
        .ok_or_else(|| format!("{id} is not a Finding of this Review; list_findings names them."))
}

fn get_section(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let id = arg(args, "section_id")?;
    let review = shown(conn, info)?;
    let s = review.sections.iter().find(|s| s.id == id).ok_or_else(|| {
        let ids: Vec<&str> = review.sections.iter().map(|s| s.id.as_str()).collect();
        format!("{id} is not a Section of this Review; it has {}.", ids.join(", "))
    })?;
    Ok(json!({ "id": s.id, "title": s.title, "kind": s.kind, "explanation": s.explanation, "impact": s.impact,
        "impact_reason": s.impact_reason, "changes": s.changes }).to_string())
}

fn get_change(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let id = arg(args, "change_id")?;
    let review = shown(conn, info)?;
    let (Some(base), Some(head)) = (&review.run.base_sha, &review.run.head_sha) else {
        return Err("The Review has no diff to read.".into());
    };
    // The Run's own commits (its refs keep them), so the lines are the ones the Review saw.
    let diff = diff::between(&info.spawner, &info.worktree, base.clone(), head.clone(), Some(&info.token))?;
    let c = diff.changes.iter().find(|c| c.id == id).ok_or_else(|| format!("{id} is not a Change of this Review."))?;
    Ok(change_text(c))
}

/// A change to the Review a Thread suggested; it takes effect only when the user Applies it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Proposal {
    pub id: i64,
    pub thread: i64,
    /// `finding_edit`, `finding` or `ignore`.
    pub kind: String,
    /// The Finding it changes; None for a new one.
    pub finding: Option<i64>,
    /// What was proposed: the fields to change, the new Finding, or the ignore `reason`.
    pub payload: Value,
    /// `pending`, `applied` or `discarded`.
    pub outcome: String,
    /// Its Finding is Posted: shown greyed "Already posted" and not appliable.
    pub posted: bool,
}

const PROPOSAL: &str = "SELECT p.id, p.thread_id, p.kind, p.finding_id, p.payload, p.outcome, f.posted_kind IS NOT NULL
    FROM proposals p LEFT JOIN findings f ON f.id = p.finding_id";

fn proposal_row(r: &rusqlite::Row) -> rusqlite::Result<Proposal> {
    Ok(Proposal {
        id: r.get(0)?,
        thread: r.get(1)?,
        kind: r.get(2)?,
        finding: r.get(3)?,
        payload: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
        outcome: r.get(5)?,
        posted: r.get(6)?,
    })
}

/// Thread `thread`'s Proposals, oldest first.
pub fn proposals(conn: &Connection, thread: i64) -> Result<Vec<Proposal>, String> {
    let mut stmt = conn.prepare(&format!("{PROPOSAL} WHERE p.thread_id = ?1 ORDER BY p.id")).map_err(err)?;
    stmt.query_map([thread], proposal_row).map_err(err)?.collect::<Result<_, _>>().map_err(err)
}

fn proposal(conn: &Connection, id: i64) -> Result<Proposal, String> {
    conn.query_row(&format!("{PROPOSAL} WHERE p.id = ?1"), [id], proposal_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| "That Proposal is gone.".into())
}

/// A pending Proposal and its Thread's PR; refused once it has an outcome.
fn pending(conn: &Connection, id: i64) -> Result<(Proposal, String), String> {
    let p = proposal(conn, id)?;
    if p.outcome != "pending" {
        return Err(format!("This Proposal was already {}.", p.outcome));
    }
    let (_, pr) = get(conn, p.thread)?;
    Ok((p, pr))
}

/// Applies Proposal `id` to the Review as shown now, marking its Finding "edited via chat".
/// Refused on a Posted Finding.
pub fn apply(conn: &Connection, id: i64) -> Result<(), String> {
    let (p, pr) = pending(conn, id)?;
    let tx = conn.unchecked_transaction().map_err(err)?;
    let finding = match p.finding {
        None => None,
        Some(f) => Some(current(conn, &pr, f)?),
    };
    if finding.as_ref().is_some_and(|f| f.posted.is_some()) {
        return Err("Already posted".into());
    }
    let changed = match (p.kind.as_str(), finding) {
        ("finding_edit", Some(f)) => {
            let n = edited(&pr_review(conn, &pr)?, &f, &p.payload)?;
            let (a, e) = (&n.anchor, &n);
            conn.execute(
                "UPDATE findings SET kind = ?2, severity = ?3, category = ?4, confidence = ?5, title = ?6, why = ?7,
                        proposed_code = ?8, file = ?9, side = ?10, start_line = ?11, end_line = ?12,
                        pre_existing = pre_existing AND ?2 = 'problem'
                 WHERE id = ?1",
                params![f.id, e.kind, e.severity, e.category, e.confidence, e.title, e.why, e.proposed_code,
                    a.file, a.side, a.start_line, a.end_line],
            )
            .map_err(err)?;
            f.id
        }
        ("ignore", Some(f)) => {
            findings::set_state(conn, f.id, "ignored", p.payload["reason"].as_str())?;
            f.id
        }
        ("finding", None) => {
            let (new, extra) = new_finding(&p.payload)?;
            let id = findings::add(conn, &pr, &new)?;
            conn.execute(
                "UPDATE findings SET evidence = ?2, proposed_code = ?3 WHERE id = ?1",
                params![id, extra.evidence.unwrap_or_default(), extra.proposed_code],
            )
            .map_err(err)?;
            id
        }
        _ => return Err("This Proposal is malformed.".into()),
    };
    conn.execute("UPDATE findings SET edited_via_chat = 1 WHERE id = ?1", [changed]).map_err(err)?;
    conn.execute("UPDATE proposals SET outcome = 'applied' WHERE id = ?1", [id]).map_err(err)?;
    tx.commit().map_err(err)
}

/// Discards Proposal `id`: the Review stays as it is.
pub fn discard(conn: &Connection, id: i64) -> Result<(), String> {
    pending(conn, id)?;
    conn.execute("UPDATE proposals SET outcome = 'discarded' WHERE id = ?1", [id]).map(drop).map_err(err)
}

fn pr_review(conn: &Connection, pr: &str) -> Result<Review, String> {
    review::load(conn, pr)?.ok_or_else(|| "This PR no longer has a Review.".into())
}

/// Finding `id` as the Review shows it now: itself, or its copy on a later Run.
fn current(conn: &Connection, pr: &str, id: i64) -> Result<Finding, String> {
    let mut stmt = conn
        .prepare(
            "WITH RECURSIVE line(id) AS (SELECT ?1 UNION SELECT f.id FROM findings f JOIN line ON f.prior_finding_id = line.id)
             SELECT id FROM line",
        )
        .map_err(err)?;
    let ids: Vec<i64> = stmt.query_map([id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let review = pr_review(conn, pr)?;
    review
        .findings
        .into_iter()
        .rev()
        .find(|f| ids.contains(&f.id))
        .ok_or_else(|| "That Finding is no longer in the Review.".into())
}

/// The fields `propose_finding_edit` may change.
const EDITABLE: [&str; 8] = ["kind", "severity", "category", "confidence", "title", "why", "proposed_code", "anchor"];

/// Finding `f` with the proposed `changes` applied, checked as the Findings panel checks an edit.
fn edited(review: &Review, f: &Finding, changes: &Value) -> Result<Finding, String> {
    let mut n = f.clone();
    let text = |key: &str, into: &mut String| {
        match &changes[key] {
            Value::Null => {}
            Value::String(s) => *into = s.trim().to_owned(),
            _ => return Err(format!("`{key}` must be text.")),
        }
        Ok(())
    };
    text("kind", &mut n.kind)?;
    text("category", &mut n.category)?;
    text("title", &mut n.title)?;
    text("why", &mut n.why)?;
    if let Some(s) = changes.get("severity") {
        n.severity = s.as_str().map(str::to_owned);
    }
    if let Some(c) = changes.get("confidence") {
        n.confidence = c.as_f64().filter(|c| (0.0..=1.0).contains(c)).ok_or("`confidence` must be from 0 to 1.")?;
    }
    if let Some(code) = changes["proposed_code"].as_str() {
        n.proposed_code = Some(code.to_owned());
    }
    if let Some(a) = changes.get("anchor") {
        n.anchor = serde_json::from_value::<Anchor>(a.clone()).map_err(|e| format!("`anchor`: {e}"))?;
    }
    findings::check(&FindingEdit { kind: n.kind.clone(), severity: n.severity.clone(), title: n.title.clone(), why: n.why.clone() })?;
    findings::check_place(review, &n.category, &n.anchor)?;
    Ok(n)
}

/// What a new Finding's Proposal carries beyond what the user writes by hand.
#[derive(serde::Deserialize)]
struct Extra {
    evidence: Option<String>,
    proposed_code: Option<String>,
}

fn new_finding(payload: &Value) -> Result<(NewFinding, Extra), String> {
    let new = serde_json::from_value(payload.clone()).map_err(|e| format!("Not a Finding: {e}."))?;
    let extra = serde_json::from_value(payload.clone()).map_err(|e| format!("Not a Finding: {e}."))?;
    Ok((new, extra))
}

/// The Finding `finding_id` names in the shown Review.
fn named(review: &Review, args: &Value) -> Result<Finding, String> {
    let id = arg(args, "finding_id")?;
    review
        .findings
        .iter()
        .find(|f| format!("f{}", f.id) == id)
        .cloned()
        .ok_or_else(|| format!("{id} is not a Finding of this Review; list_findings names them."))
}

fn file(conn: &Connection, info: &ThreadInfo, kind: &str, finding: Option<i64>, payload: &Value) -> Result<String, String> {
    conn.execute(
        "INSERT INTO proposals (thread_id, kind, finding_id, payload, at) VALUES (?1, ?2, ?3, ?4, datetime('now'))",
        params![info.thread_id, kind, finding, payload.to_string()],
    )
    .map_err(err)?;
    Ok("Proposed. The person sees it as a card and Applies or Discards it; nothing changes until they Apply.".into())
}

fn propose_finding_edit(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let review = shown(conn, info)?;
    let f = named(&review, args)?;
    let changes: serde_json::Map<String, Value> =
        EDITABLE.iter().filter_map(|k| Some((k.to_string(), args.get(*k)?.clone()))).collect();
    if changes.is_empty() {
        return Err(format!("Propose at least one change: {}.", EDITABLE.join(", ")));
    }
    let changes = Value::Object(changes);
    edited(&review, &f, &changes)?;
    file(conn, info, "finding_edit", Some(f.id), &changes)
}

fn propose_finding(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let (new, _) = new_finding(args)?;
    findings::check_new(conn, &info.pr, &new)?;
    file(conn, info, "finding", None, args)
}

fn propose_ignore(conn: &Connection, info: &ThreadInfo, args: &Value) -> Result<String, String> {
    let reason = arg(args, "reason")?;
    let f = named(&shown(conn, info)?, args)?;
    file(conn, info, "ignore", Some(f.id), &json!({ "reason": reason }))
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}
