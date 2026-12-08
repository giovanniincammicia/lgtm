//! The test harness's fake programs in one binary, so they run on every OS: it acts as the
//! program it is installed as (`<root>/bin/gh`, `claude`, `git`, `editor`, the opener...),
//! and records its calls under `<root>`, two levels above its own path.

use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio, exit},
    thread,
    time::Duration,
};

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--fake-sleep") {
        thread::sleep(Duration::from_secs(300));
        return;
    }
    let argv0 = PathBuf::from(env::args_os().next().unwrap_or_default());
    let name = argv0.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let root = own_path(&argv0).parent().and_then(Path::parent).unwrap().to_path_buf();
    let code = match name.as_str() {
        "gh" => gh(&root, &args),
        "claude" => claude(&root, &args),
        "git" => git(&root, &args),
        "editor" => {
            let cwd = env::current_dir().unwrap();
            append(&root, "editor.calls", &format!("{} {} | {}", args.len(), args.join(" "), cwd.display()));
            0
        }
        // An editor left open: records its pid, then stays.
        "stay-open" => {
            fs::write(root.join("editor.pid"), format!("{}\n", std::process::id())).unwrap();
            thread::sleep(Duration::from_secs(300));
            0
        }
        // The system opener: xdg-open on Linux gets the target as its argument; the `open`
        // crate's powershell on Windows gets it in OPEN_RS_TARGET.
        "xdg-open" | "powershell" => {
            let target = env::var("OPEN_RS_TARGET").unwrap_or_else(|_| args.join(" "));
            append(&root, "opener.calls", &target);
            // Fails like an unhandled scheme does.
            if root.join("fixtures/opener.fail").exists() { 4 } else { 0 }
        }
        other => {
            eprintln!("fake: no fake named {other}");
            2
        }
    };
    exit(code);
}

/// Where this fake was started from, as a shell finds it: `argv0` itself when it names a
/// folder, else the first PATH match. Not `current_exe`, which follows the symlink.
fn own_path(argv0: &Path) -> PathBuf {
    if argv0.parent().is_some_and(|p| !p.as_os_str().is_empty()) {
        return argv0.to_path_buf();
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let names = [argv0.to_path_buf(), argv0.with_extension(env::consts::EXE_EXTENSION)];
    env::split_paths(&path)
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
        .expect("the fake is on PATH")
}

fn append(root: &Path, file: &str, line: &str) {
    // One write per line, so fakes running at once never interleave theirs.
    let mut f = fs::OpenOptions::new().create(true).append(true).open(root.join(file)).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// Answers from `<root>/fixtures/gh/*.{match,out,err}`: a fixture matches when its text
/// appears in "GH_TOKEN=<token> <args>", so fixtures can answer per account. A fixture with
/// an .err file prints its .out to stdout (as gh does for GraphQL partial errors), the .err
/// to stderr, and exits 1.
fn gh(root: &Path, args: &[String]) -> i32 {
    let mut line = args.join(" ");
    // A request body on stdin (`--input -`) is part of the call: recorded and matched with the args.
    if format!(" {line} ").contains(" --input - ") {
        let mut body = String::new();
        std::io::stdin().read_to_string(&mut body).unwrap();
        line = format!("{line} {}", body.trim_end_matches('\n'));
    }
    let token = env::var("GH_TOKEN").unwrap_or_default();
    append(root, "gh.calls", &line);
    append(root, "gh.tokens", &token);
    let padded = format!(" {line} ");
    if [" -X POST ", " -X PATCH ", " -X PUT ", " -X DELETE ", " --method "].iter().any(|w| padded.contains(w))
        || line.contains("mutation")
    {
        append(root, "gh.writes", &line);
    }
    let haystack = format!("GH_TOKEN={token} {line}");
    let mut matches: Vec<PathBuf> = fs::read_dir(root.join("fixtures/gh"))
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "match")).collect())
        .unwrap_or_default();
    matches.sort();
    for m in matches {
        if haystack.contains(&read(&m).unwrap()) {
            print!("{}", read(&m.with_extension("out")).unwrap_or_default());
            if let Some(err) = read(&m.with_extension("err")) {
                eprint!("{err}");
                return 1;
            }
            return 0;
        }
    }
    eprintln!("fake gh: no fixture matches: {line}");
    1
}

/// Records every call to `<root>/git.calls`. With `<root>/fixtures/git.version` it prints
/// that version; otherwise it runs the real git, the first one on PATH after `<root>/bin`.
fn git(root: &Path, args: &[String]) -> i32 {
    append(root, "git.calls", &args.join(" "));
    if let Some(v) = read(&root.join("fixtures/git.version")) {
        println!("git version {}", v.trim_end());
        return 0;
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let real = env::split_paths(&path)
        .skip(1)
        .map(|d| d.join(format!("git{}", env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
        .expect("a real git on PATH");
    Command::new(real).args(args).status().unwrap().code().unwrap_or(1)
}

/// Replays `<root>/fixtures/claude.jsonl`, or acts as a review Run's or a chat Thread's MCP
/// client when scripted.
fn claude(root: &Path, args: &[String]) -> i32 {
    append(root, "claude.calls", &args.join(" "));
    // One record per spawn: cwd RS argv (US-separated) RS the isolation-relevant env (US-separated).
    let mut env: Vec<String> = env::vars()
        // Windows may keep its own spelling, `Path`, for the PATH the app set.
        .map(|(k, v)| (if k.eq_ignore_ascii_case("PATH") { "PATH".into() } else { k }, v))
        .filter(|(k, _)| {
            let upper = k.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
            k == "PATH" || k == "ANTHROPIC_BASE_URL" || (upper && (k.starts_with("CLAUDE") || k.starts_with("DISABLE_")))
        })
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    env.sort();
    let mut record = format!("{}\x1e", env::current_dir().unwrap().display());
    for a in args {
        record += &format!("{a}\x1f");
    }
    record.push('\x1e');
    for e in env {
        record += &format!("{e}\x1f");
    }
    append(root, "claude.spawns", &record);
    let n = read(&root.join("claude.spawns")).unwrap().lines().count().to_string();

    if let Some(hook) = read(&root.join("claude.grandchild")) {
        grandchild(root, &serde_json::from_str(&hook).unwrap());
    }
    let fixture = |f: &str| root.join("fixtures").join(f);
    // With fixtures/claude.handle-uri.fail, the CLI's link handler fails like an unknown flag does.
    if args.first().is_some_and(|a| a == "--handle-uri") && fixture("claude.handle-uri.fail").exists() {
        return 1;
    }
    if args.first().is_some_and(|a| a == "--version") {
        return match read(&fixture("claude.version")) {
            Some(v) => {
                print!("{v}");
                0
            }
            None => 1,
        };
    }
    let input_stream = args.windows(2).any(|w| w[0] == "--input-format" && w[1] == "stream-json");
    if fixture("chat.script").exists() && input_stream && has(args, "--mcp-config") {
        return chat(root, &n, args);
    }
    if fixture("claude.script").exists() && has(args, "--mcp-config") {
        return run(root, &n, args);
    }
    if args.len() >= 2 && args[0] == "auth" && args[1] == "status" {
        return match read(&fixture("claude.auth")) {
            Some(s) => {
                print!("{s}");
                0
            }
            None => {
                println!(r#"{{"loggedIn":false}}"#);
                1
            }
        };
    }
    if let Some(t) = read(&fixture("claude.jsonl")) {
        print!("{t}");
        std::io::stdout().flush().unwrap();
    }
    // Whatever the app wrote to stdin (prompt, control messages), kept per spawn.
    let mut stdin = Vec::new();
    std::io::stdin().read_to_end(&mut stdin).unwrap();
    fs::write(root.join(format!("claude.stdin.{n}")), stdin).unwrap();
    0
}

/// `<root>/claude.grandchild` ({"cwd": "<part of the cwd>", "wait": bool}): when the cwd
/// matches, starts a long-lived grandchild, writes its pid to `<root>/grandchild.pid`, and
/// with `wait` blocks on it.
fn grandchild(root: &Path, hook: &Value) {
    let cwd = env::current_dir().unwrap();
    if !cwd.to_string_lossy().contains(hook["cwd"].as_str().unwrap_or("")) {
        return;
    }
    let mut child = Command::new(env::current_exe().unwrap())
        .arg("--fake-sleep")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fs::write(root.join("grandchild.pid"), format!("{}\n", child.id())).unwrap();
    if hook["wait"] == true {
        child.wait().unwrap();
    }
}

fn out(line: &Value) {
    println!("{line}");
}

fn sleep(step: &Value) {
    thread::sleep(Duration::from_secs_f64(step["sleep"].as_f64().unwrap()));
}

/// The app's MCP server, spawned from `--mcp-config` as the CLI would.
struct Mcp {
    name: String,
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Mcp {
    fn start(args: &[String]) -> Mcp {
        let config: Value = serde_json::from_str(after(args, "--mcp-config").unwrap()).unwrap();
        let (name, server) = config["mcpServers"].as_object().unwrap().iter().next().unwrap();
        let server_args: Vec<&str> =
            server["args"].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap()).collect()).unwrap_or_default();
        let mut child = Command::new(server["command"].as_str().unwrap())
            .args(server_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Mcp { name: name.clone(), _child: child, stdin, stdout: BufReader::new(stdout), next_id: 0 }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}));
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn handshake(&mut self) -> Value {
        let client = json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "fake", "version": "0"}});
        self.rpc("initialize", client);
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        self.rpc("tools/list", json!({}))["result"]["tools"].clone()
    }

    /// Calls `tool`: (is an error, the result's text, the raw reply).
    fn call(&mut self, tool: &str, args: &Value) -> (bool, String, Value) {
        let reply = self.rpc("tools/call", json!({"name": tool, "arguments": args}));
        let result = &reply["result"];
        let text: String =
            result["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
        let error = result["isError"] == true || reply.get("error").is_some();
        (error, text, reply)
    }
}

/// A review Run: an MCP client driven by `<root>/fixtures/claude.script`, a JSON list of steps:
///   {"call": "<tool>", "args": {...}}  calls an app tool; the reply goes to <root>/claude.mcp.jsonl
///   {"emit": {...}}                    prints one stream-json line
///   {"exit": n}                        exits at once with code n (a crash or early quit)
///   {"sleep": seconds}                 waits (to outlive the app's grace period)
/// After the last step it prints a result line and exits 0.
fn run(root: &Path, n: &str, args: &[String]) -> i32 {
    // The Run's prompt; the app closes stdin after it.
    let mut prompt = Vec::new();
    std::io::stdin().read_to_end(&mut prompt).unwrap();
    fs::write(root.join(format!("claude.stdin.{n}")), prompt).unwrap();

    let mut mcp = Mcp::start(args);
    // The real CLI tries the newer handshake first and falls back when the server lacks it.
    mcp.rpc("server/discover", json!({}));
    let tools = mcp.handshake();
    fs::write(root.join("claude.tools.json"), tools.to_string()).unwrap();
    let name = mcp.name.clone();
    out(&json!({"type": "system", "subtype": "init", "session_id": "fake-1", "mcp_servers": [{"name": name, "status": "connected"}]}));

    let script: Value = serde_json::from_str(&read(&root.join("fixtures/claude.script")).unwrap()).unwrap();
    for step in script.as_array().unwrap() {
        if let Some(tool) = step["call"].as_str() {
            let (error, text, reply) = mcp.call(tool, step.get("args").unwrap_or(&json!({})));
            let text = if text.is_empty() { reply.get("error").unwrap_or(&Value::Null).to_string() } else { text };
            append(root, "claude.mcp.jsonl", &json!({"tool": tool, "error": error, "text": text}).to_string());
        } else if let Some(line) = step.get("emit") {
            out(line);
        } else if let Some(code) = step["exit"].as_i64() {
            exit(code as i32);
        } else if step.get("sleep").is_some() {
            sleep(step);
        }
    }
    out(&json!({"type": "result", "subtype": "success", "is_error": false, "session_id": "fake-1",
        "usage": {"input_tokens": 1200, "output_tokens": 340}, "total_cost_usd": 0.0421}));
    0
}

/// A chat Thread: a long-lived stream-json session driven by `<root>/fixtures/chat.script`,
/// and the MCP client of the app's chat server. The script is a JSON list of turns; each user
/// message on stdin plays the next turn. A turn is a list of steps:
///   {"text": "..."}                     prints an assistant text block
///   {"call": "<tool>", "args": {...}}   prints the tool_use, calls the app's chat tool, prints
///                                       its tool_result; the reply goes to <root>/chat.mcp.jsonl
///   {"ask": "<tool>", "input": {...}}   asks the app's permission (can_use_tool) and waits for
///                                       the answer, kept in <root>/chat.permissions.jsonl
///   {"wait_interrupt": true}            blocks until the app sends `interrupt`, then ends the
///                                       turn as the CLI does (error_during_execution)
///   {"sleep": seconds}
/// Every stdin line is appended to <root>/claude.stdin.<n>. A turn not interrupted ends with a
/// success result line. Like the CLI, `total_cost_usd` is the session's running total (kept
/// across `--resume`) while `usage` is the turn's own.
///
/// `--resume <id>` continues session <id>: its next turn is the script's next one. With
/// <root>/fixtures/chat.resume_fails present it fails as the CLI does for an unknown session.
fn chat(root: &Path, n: &str, args: &[String]) -> i32 {
    let resume = after(args, "--resume");
    let session = resume.map_or(format!("chat-{n}"), str::to_owned);
    let state_file = root.join(format!("chat.session.{session}.json"));
    let mut mcp = Mcp::start(args);

    if resume.is_some() && root.join("fixtures/chat.resume_fails").exists() {
        out(&json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "session_id": session,
            "num_turns": 0, "usage": {"input_tokens": 0, "output_tokens": 0}, "total_cost_usd": 0}));
        eprintln!("No conversation found with session ID: {session}");
        return 1;
    }

    let tools = mcp.handshake();
    fs::write(root.join("chat.tools.json"), tools.to_string()).unwrap();
    let turns: Value = serde_json::from_str(&read(&root.join("fixtures/chat.script")).unwrap()).unwrap();
    let (mut turn_no, mut cost) = (0usize, 0.0f64);
    if resume.is_some() {
        let state: Value = serde_json::from_str(&read(&state_file).unwrap()).unwrap();
        (turn_no, cost) = (state[0].as_u64().unwrap() as usize, state[1].as_f64().unwrap());
    }
    let stdin_file = root.join(format!("claude.stdin.{n}"));
    let mut stdin = std::io::stdin().lock();
    let mut read_msg = || -> Value {
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap() == 0 {
            exit(0);
        }
        fs::OpenOptions::new().create(true).append(true).open(&stdin_file).unwrap().write_all(line.as_bytes()).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    let assistant = |block: Value| {
        out(&json!({"type": "assistant", "session_id": session, "message": {"role": "assistant", "content": [block]}}))
    };
    let name = mcp.name.clone();
    let mut uses = 0;
    loop {
        let msg = read_msg();
        if msg["type"] != "user" {
            continue;
        }
        if turn_no == 0 {
            out(&json!({"type": "system", "subtype": "init", "session_id": session}));
        }
        let steps = turns.get(turn_no).cloned().unwrap_or(json!([{"text": "(no more script)"}]));
        turn_no += 1;
        let mut interrupted = false;
        for step in steps.as_array().unwrap() {
            if let Some(text) = step.get("text") {
                assistant(json!({"type": "text", "text": text}));
            } else if let Some(tool) = step["call"].as_str() {
                uses += 1;
                let use_id = format!("toolu_{uses}");
                let args = step.get("args").cloned().unwrap_or(json!({}));
                assistant(json!({"type": "tool_use", "id": use_id, "name": format!("mcp__{name}__{tool}"), "input": args}));
                let (error, text, _) = mcp.call(tool, &args);
                append(root, "chat.mcp.jsonl", &json!({"tool": tool, "error": error, "text": text}).to_string());
                out(&json!({"type": "user", "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": use_id, "content": text, "is_error": error}]}}));
            } else if let Some(tool) = step["ask"].as_str() {
                uses += 1;
                let use_id = format!("toolu_{uses}");
                let input = step.get("input").cloned().unwrap_or(json!({}));
                let request_id = format!("perm-{uses}");
                assistant(json!({"type": "tool_use", "id": use_id, "name": tool, "input": input}));
                out(&json!({"type": "control_request", "request_id": request_id, "request": {
                    "subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": use_id}}));
                let answer = loop {
                    let answer = read_msg();
                    if answer["type"] == "control_response" && answer["response"]["request_id"] == request_id.as_str() {
                        break answer;
                    }
                };
                let response = &answer["response"]["response"];
                append(root, "chat.permissions.jsonl", &json!({"tool": tool, "response": response}).to_string());
                out(&json!({"type": "user", "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": use_id, "content": response["message"].as_str().unwrap_or(""),
                     "is_error": true}]}}));
            } else if step.get("wait_interrupt").is_some() {
                let req = loop {
                    let req = read_msg();
                    if req["type"] == "control_request" && req["request"]["subtype"] == "interrupt" {
                        break req;
                    }
                };
                out(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": req["request_id"], "response": {}}}));
                cost += 0.001;
                out(&json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "session_id": session,
                    "usage": {"input_tokens": 10, "output_tokens": 1}, "total_cost_usd": cost}));
                interrupted = true;
                break;
            } else if step.get("sleep").is_some() {
                sleep(step);
            }
        }
        if !interrupted {
            cost += 0.01;
            out(&json!({"type": "result", "subtype": "success", "is_error": false, "session_id": session,
                "usage": {"input_tokens": 1000, "output_tokens": 200}, "total_cost_usd": cost}));
        }
        fs::write(&state_file, json!([turn_no, cost]).to_string()).unwrap();
    }
}
