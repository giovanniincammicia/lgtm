//! Agent: spawns `claude -p` with the isolation recipes (ADR 0002) and speaks stream-json and
//! the control protocol over its stdin/stdout.

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::spawn::Spawner;

/// Flags every spawn shares: no user or project settings, hooks, plugins, skills or MCP
/// servers, and only read tools (`--restricted` alone still lists the write tools). The CLI
/// ships builtin plugins that load even from an empty env; the two that can be switched off
/// are (the security one can't).
const ISOLATION: [&str; 9] = [
    "--restricted",
    "--setting-sources",
    "",
    "--settings",
    r#"{"disableAllHooks":true,"enabledPlugins":{"cc-plugin-agents-md@builtin":false,"cc-plugin-plugin-authoring@builtin":false}}"#,
    "--strict-mcp-config",
    "--tools",
    "Read,Grep,Glob",
    "--disable-slash-commands",
];

/// What another agent session sets for its own children (when the app starts from its shell):
/// a `claude` that inherits them thinks it runs inside that session.
const SESSION_MARKERS: [&str; 6] = [
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_PID",
];
const SESSION_MARKER_PREFIXES: [&str; 5] =
    ["CLAUDE_CODE_SESSION_", "CLAUDE_CODE_HOST_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_AGENT_SDK_", "CLAUDE_DESKTOP_"];

/// Removes only the agent-session markers. Provider settings (`ANTHROPIC_*`,
/// `CLAUDE_CODE_USE_BEDROCK`/`_VERTEX`, `CLAUDE_CONFIG_DIR`, `DISABLE_*`) are the user's and pass through.
pub(crate) fn drop_session_markers(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        if SESSION_MARKERS.contains(&&*k) || SESSION_MARKER_PREFIXES.iter().any(|p| k.starts_with(p)) {
            cmd.env_remove(&key);
        }
    }
}

/// Telemetry off: nothing leaves the machine except the model traffic itself.
const ENV: [(&str, &str); 3] = [
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("DISABLE_TELEMETRY", "1"),
    ("DISABLE_ERROR_REPORTING", "1"),
];

/// Said to the model when it calls a tool outside the allow-list; the turn goes on.
const DENY: &str = "That tool is not available here: this session is read-only.";

/// A model the installed CLI offers, from its `initialize` reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    /// The alias passed to `--model` and stored in settings.
    pub value: String,
    pub display_name: String,
    pub resolved_model: String,
    /// Starts with the model's full name: "Opus 5.5 · Best for everyday, complex tasks".
    #[serde(default)]
    pub description: String,
    /// The only values `--effort` may take for this model; empty when it has no effort.
    #[serde(default)]
    pub supported_effort_levels: Vec<String>,
}

pub enum Recipe {
    /// A review Run: one prompt, no prompts back, no session kept.
    Run,
    /// A chat Thread: stream-json in, a session kept for `--resume`, and every tool call
    /// outside the allow-list quietly denied.
    Thread,
    /// A Thread relaunched on its kept session (`--resume <id>`) with the same flags.
    ResumeThread(String),
}

pub struct AgentSpec {
    pub recipe: Recipe,
    /// The PR worktree.
    pub cwd: PathBuf,
    /// `--mcp-config` JSON. Its server must be named `review` for a Run, `chat` for a Thread.
    pub mcp_config: String,
    /// A `Model::value`.
    pub model: String,
    /// One of the model's `supported_effort_levels`, or `None` for the CLI's default.
    pub effort: Option<String>,
    /// A Run's whole prompt, or a Thread's first message.
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The end of a turn.
    Result(Usage),
    RateLimit(RateLimit),
    /// Any other stream-json line, as sent.
    Other(Value),
}

/// Usage from a turn's result line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usage {
    /// `success`, or an error kind such as `error_during_execution` after an interrupt.
    pub subtype: String,
    pub is_error: bool,
    pub session_id: String,
    pub tokens: Tokens,
    /// The CLI's list-price estimate, not what a subscription is charged.
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

/// The subscription windows from a `rate_limit_event`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateLimit {
    pub status: String,
    /// By window name (`five_hour`, `seven_day`).
    #[serde(default, rename = "unifiedWindows")]
    pub windows: BTreeMap<String, Window>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// 0–1.
    pub utilization: f64,
    /// Unix seconds.
    #[serde(rename = "resetsAt")]
    pub resets_at: i64,
}

#[derive(Deserialize)]
struct ResultLine {
    subtype: String,
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    usage: Tokens,
    #[serde(default)]
    total_cost_usd: f64,
}

impl Model {
    /// The name a Review shows, e.g. "Opus 5.5": the description's lead, else the display name.
    pub fn name(&self) -> &str {
        match self.description.split_once(" · ") {
            Some((lead, _)) if !lead.is_empty() => lead,
            _ => &self.display_name,
        }
    }
}

/// A running `claude` process.
pub struct Agent {
    pid: u32,
    spawner: Arc<Spawner>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    events: mpsc::Receiver<Event>,
    reader: Option<thread::JoinHandle<Option<ExitStatus>>>,
}

impl Agent {
    /// Every line the process prints, parsed; ends when it exits.
    pub fn events(&self) -> &mpsc::Receiver<Event> {
        &self.events
    }

    /// Sends a Thread its next user message.
    pub fn send(&self, text: &str) -> Result<(), String> {
        self.write(&json!({"type": "user", "message": {"role": "user", "content": text}}))
    }

    /// Stops the current turn; the process stays up for the next message.
    pub fn interrupt(&self) -> Result<(), String> {
        self.write(&json!({"type": "control_request", "request_id": "interrupt", "request": {"subtype": "interrupt"}}))
    }

    /// Kills the process and everything it started (its process group or job).
    pub fn kill(&self) {
        self.spawner.kill(self.pid);
    }

    /// Closes stdin and waits for the process to exit.
    pub fn close(mut self) -> Option<ExitStatus> {
        self.stdin.lock().unwrap().take();
        self.reader.take()?.join().ok().flatten()
    }

    fn write(&self, message: &Value) -> Result<(), String> {
        write_line(&self.stdin, &format!("{message}\n"))
    }

    fn spawn(spawner: &Arc<Spawner>, cwd: &Path, args: &[&str]) -> Result<Agent, String> {
        let mut cmd = Command::new("claude");
        cmd.args(args).current_dir(cwd);
        drop_session_markers(&mut cmd);
        cmd.envs(ENV).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = spawner
            .spawn(cmd)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => {
                    "claude is not installed, so reviews and chat are unavailable. Settings → Doctor says how to install it.".to_owned()
                }
                _ => format!("could not start claude: {e}"),
            })?;
        let pid = child.id();
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let (stdout, mut stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (tx, events) = mpsc::channel();
        let (owner, spawner, deny_to) = (spawner.clone(), spawner.clone(), stdin.clone());
        let reader = thread::spawn(move || {
            let errors = thread::spawn(move || {
                let mut s = String::new();
                let _ = stderr.read_to_string(&mut s);
                s
            });
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    spawner.log("claude printed a line that is not JSON");
                    continue;
                };
                if v["type"] == "control_request" && v["request"]["subtype"] == "can_use_tool" {
                    spawner.log(&format!("denied tool {}", v["request"]["tool_name"]));
                    let deny = json!({"type": "control_response", "response": {"subtype": "success",
                        "request_id": v["request_id"], "response": {"behavior": "deny", "message": DENY}}});
                    let _ = write_line(&deny_to, &format!("{deny}\n"));
                }
                let _ = tx.send(event(v));
            }
            let status = child.wait().ok();
            spawner.forget(child.id());
            let errors = errors.join().unwrap_or_default();
            if let Some(s) = status.filter(|s| !s.success()) {
                spawner.log(&format!("claude exited with {s}: {}", errors.trim()));
            }
            status
        });
        Ok(Agent { pid, spawner: owner, stdin, events, reader: Some(reader) })
    }
}

impl Drop for Agent {
    /// Dropping an Agent closes its stdin, which ends a Thread; a Run finishes on its own.
    fn drop(&mut self) {
        self.stdin.lock().unwrap().take();
    }
}

fn write_line(stdin: &Mutex<Option<ChildStdin>>, line: &str) -> Result<(), String> {
    let mut stdin = stdin.lock().unwrap();
    let pipe = stdin.as_mut().ok_or("claude's input is closed")?;
    pipe.write_all(line.as_bytes()).and_then(|_| pipe.flush()).map_err(|e| format!("write to claude: {e}"))
}

fn event(v: Value) -> Event {
    let parsed = match v["type"].as_str() {
        Some("result") => serde_json::from_value::<ResultLine>(v.clone()).ok().map(|r| {
            Event::Result(Usage {
                subtype: r.subtype,
                is_error: r.is_error,
                session_id: r.session_id,
                tokens: r.usage,
                estimated_cost_usd: r.total_cost_usd,
            })
        }),
        Some("rate_limit_event") => serde_json::from_value(v["rate_limit_info"].clone()).ok().map(Event::RateLimit),
        _ => None,
    };
    parsed.unwrap_or(Event::Other(v))
}

/// Asks the CLI which models and effort levels it offers. Only `initialize` is sent, so no
/// model turn runs.
pub fn models(spawner: &Arc<Spawner>, cwd: &Path) -> Result<Vec<Model>, String> {
    let mut args = vec!["-p", "--output-format", "stream-json", "--verbose", "--input-format", "stream-json"];
    args.extend(ISOLATION);
    args.extend(["--permission-mode", "dontAsk", "--permission-prompts", "none", "--no-session-persistence"]);
    let agent = Agent::spawn(spawner, cwd, &args)?;
    agent.write(&json!({"type": "control_request", "request_id": "initialize", "request": {"subtype": "initialize", "hooks": null}}))?;
    // The reply also carries the account's email: parse the models out, never log it.
    let reply = agent.events().iter().find_map(|e| match e {
        Event::Other(v) if v["type"] == "control_response" && v["response"]["request_id"] == "initialize" => {
            Some(v["response"].clone())
        }
        _ => None,
    });
    agent.close();
    let reply = reply.ok_or("claude exited before listing its models (see the log)")?;
    if reply["subtype"] != "success" {
        return Err(format!("claude could not list its models: {}", reply["error"]));
    }
    serde_json::from_value(reply["response"]["models"].clone()).map_err(|e| format!("claude's model list: {e}"))
}

/// Starts a Run or a Thread with its recipe, once `spec.effort` is known to be one the
/// model supports (the CLI silently ignores any other value).
pub fn start(spawner: &Arc<Spawner>, models: &[Model], spec: AgentSpec) -> Result<Agent, String> {
    let model = models
        .iter()
        .find(|m| m.value == spec.model)
        .ok_or_else(|| format!("claude has no model {:?}", spec.model))?;
    if let Some(effort) = &spec.effort
        && !model.supported_effort_levels.contains(effort)
    {
        return Err(format!("{} has no effort level {effort:?}", model.display_name));
    }
    let mut args = vec!["-p", "--output-format", "stream-json", "--verbose"];
    if let Recipe::Thread | Recipe::ResumeThread(_) = spec.recipe {
        args.extend(["--input-format", "stream-json"]);
    }
    args.extend(ISOLATION);
    args.push("--mcp-config");
    args.push(spec.mcp_config.as_str());
    match spec.recipe {
        // The app's own MCP tools need an allow rule, or dontAsk denies them too.
        Recipe::Run => args.extend([
            "--allowedTools",
            "mcp__review",
            "--permission-mode",
            "dontAsk",
            "--permission-prompts",
            "none",
            "--no-session-persistence",
        ]),
        Recipe::Thread | Recipe::ResumeThread(_) => args.extend([
            "--allowedTools",
            "mcp__chat",
            "--permission-prompt-tool",
            "stdio",
            "--permission-mode",
            "default",
        ]),
    }
    args.extend(["--model", &spec.model]);
    if let Some(effort) = &spec.effort {
        args.extend(["--effort", effort]);
    }
    if let Recipe::ResumeThread(id) = &spec.recipe {
        args.extend(["--resume", id]);
    }
    let agent = Agent::spawn(spawner, &spec.cwd, &args)?;
    match spec.recipe {
        // On stdin, not argv: the variadic flags would swallow it, and argv caps one
        // argument at 128 KB. Closing stdin right after is what lets the Run start.
        Recipe::Run => {
            write_line(&agent.stdin, &spec.prompt)?;
            agent.stdin.lock().unwrap().take();
        }
        Recipe::Thread | Recipe::ResumeThread(_) => agent.send(&spec.prompt)?,
    }
    Ok(agent)
}
