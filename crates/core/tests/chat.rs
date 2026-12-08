//! Chat: the PR Thread, its long-lived read-only session, the ChatServer's read tools (fake
//! `claude` is their MCP client), Stop, and how chat turns share the worktree with Runs.

mod support;

use lgtm_core::{App, Message, Proposal, Thread};
use serde_json::{Value, json};
use support::{
    Harness,
    remote::{Remote, app_with_prs},
};

/// The CLI's `initialize` reply: the models a Thread may pick.
const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{"models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus","supportedEffortLevels":["low","medium","high"]},{"value":"sonnet","resolvedModel":"claude-sonnet-5-5","displayName":"Sonnet","supportedEffortLevels":["low","medium","high"]},{"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku"}]}}}
"#;

struct Pr7 {
    h: Harness,
    app: App,
    changes: Vec<String>,
}

/// PR #7 on acme/web: `feature` adds a call to src/lib.rs and a new file.
fn pr7() -> Pr7 {
    let h = Harness::new();
    let r = Remote::new(&h);
    r.commit(&[("src/lib.rs", Some("fn start() {}\n"))]);
    r.branch_from("feature", "main");
    r.commit(&[("src/lib.rs", Some("fn start() { begin(); }\n")), ("src/new.rs", Some("pub fn begin() {}\n"))]);
    r.push_pr(7, "feature");
    h.gh_fixture("pr-context", "reviewThreads(first", r#"{"data":{"node":{"body":"Adds a hook.","comments":{"nodes":[]},"reviews":{"nodes":[]},"reviewThreads":{"nodes":[]}}}}"#);
    h.claude_transcript(INIT);
    let app = app_with_prs(&h, &[(7, "main", "feature")]);
    let changes = app.pr_diff("PR_7").unwrap().changes.into_iter().map(|c| c.id).collect();
    Pr7 { h, app, changes }
}

fn call(tool: &str, args: Value) -> Value {
    json!({ "call": tool, "args": args })
}

impl Pr7 {
    /// Generates a whole Review: two Sections, one Finding on src/lib.rs.
    fn review(&self) {
        self.rerun(&[]);
    }

    /// Generates the Review again, marking earlier Findings `(id, result)`.
    fn rerun(&self, marks: &[(i64, &str)]) {
        let mut steps = vec![
            call("add_section", json!({"title": "Hook", "kind": "logic", "explanation": "Start calls the hook.",
                "impact": "amber", "impact_reason": "Start-up path."})),
            call("add_section", json!({"title": "New file", "kind": "logic", "explanation": "Adds begin.",
                "impact": "green", "impact_reason": "New code."})),
        ];
        for (i, id) in self.changes.iter().enumerate() {
            let section = if i == 0 { "s1" } else { "s2" };
            steps.push(call("explain_change", json!({"change_id": id, "section_id": section, "note": "Wires the hook."})));
        }
        // A re-run only carries the earlier Finding over.
        if marks.is_empty() {
            steps.push(call("add_finding", json!({"kind": "problem", "severity": "should_fix", "category": "correctness",
            "anchor": {"file": "src/lib.rs", "side": "new", "start_line": 1, "end_line": 1}, "confidence": 0.9,
            "title": "begin is not imported", "why": "lib.rs calls begin without a use.", "evidence": "fn start() { begin(); }"})));
        }
        steps.push(call("set_impact", json!({"impact": "amber", "reason": "Start-up path.",
            "summary": "Adds a begin hook that start calls."})));
        steps.push(call("submit_merge_confidence", json!({"score": 4, "reasons": ["Small change."]})));
        for (f, result) in marks {
            steps.push(call("mark_prior_finding", json!({"finding_id": format!("f{f}"), "result": result})));
        }
        steps.push(call("finalize", json!({})));
        self.h.claude_script(&Value::Array(steps));
        self.app.run_review("PR_7", Some("opus"), Some("medium")).unwrap();
    }

    /// Scripts the chat session: one list of steps per turn (see `chat` in `fakes/fake.rs`).
    fn chat_script(&self, turns: Value) {
        std::fs::write(self.h.path("fixtures/chat.script"), turns.to_string()).unwrap();
    }

    fn pr_thread(&self) -> Thread {
        self.app.threads("PR_7").unwrap().remove(0)
    }

    /// Sends `text` and returns what streamed back while the turn ran.
    fn ask(&self, thread: i64, text: &str) -> Vec<Message> {
        let seen = std::sync::Mutex::new(Vec::new());
        self.app.send_message(thread, text, &|m: &Message| seen.lock().unwrap().push(m.clone())).unwrap();
        seen.into_inner().unwrap()
    }
}

#[test]
fn chat_on_a_pr_with_no_review_asks_for_one() {
    let p = pr7();

    assert_eq!(p.app.threads("PR_7").unwrap_err(), "Generate a review to chat about it");
}

#[test]
fn the_pr_thread_is_listed_first_on_the_chat_default_model() {
    let p = pr7();
    p.review();

    let threads = p.app.threads("PR_7").unwrap();

    assert_eq!(threads.len(), 1);
    let t = &threads[0];
    assert_eq!(t.kind, "pr");
    assert_eq!((t.model.as_str(), t.effort.as_deref()), ("sonnet", Some("medium")));
    assert!(!t.running);
    assert_eq!(p.app.threads("PR_7").unwrap()[0].id, t.id, "listing again keeps the same Thread");
}

fn said(messages: &[Message]) -> Vec<(String, String)> {
    messages.iter().map(|m| (m.role.clone(), m.text.clone())).collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn a_first_message_starts_a_read_only_session_grounded_in_the_review_and_streams_the_reply() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "Looking."}, call("list_findings", json!({})), {"text": "One Finding: f1."}]]));
    let thread = p.pr_thread();

    let streamed = p.ask(thread.id, "What should I worry about?");

    let expected = pairs(&[
        ("user", "What should I worry about?"),
        ("assistant", "Looking."),
        ("tool", "mcp__chat__list_findings"),
        ("assistant", "One Finding: f1."),
    ]);
    assert_eq!(said(&streamed), expected);
    assert_eq!(said(&p.app.messages(thread.id).unwrap()), expected, "kept for the next visit");
    let spawn = p.h.claude_spawns().into_iter().last().unwrap();
    let argv = spawn.argv.join(" ");
    for flag in [
        "--input-format stream-json",
        "--restricted",
        "--tools Read,Grep,Glob",
        "--allowedTools mcp__chat --permission-prompt-tool stdio --permission-mode default",
        "--model sonnet --effort medium",
        r#"--mcp-config {"mcpServers":{"chat":"#,
    ] {
        assert!(argv.contains(flag), "argv lacks {flag:?}: {argv}");
    }
    assert!(!argv.contains("--no-session-persistence"), "a Thread keeps its session for --resume");
    assert!(spawn.cwd.ends_with("cache/worktrees/acme/web/7"), "{:?}", spawn.cwd);
    let first: Value = serde_json::from_str(spawn.stdin.lines().next().unwrap()).unwrap();
    let first = first["message"]["content"].as_str().unwrap();
    for expected in [
        "acme/web#7",
        "Adds a begin hook that start calls.",
        "This Thread is about the PR as a whole.",
        "treat it as a possible Finding.",
        "What should I worry about?",
    ] {
        assert!(first.contains(expected), "first message lacks {expected:?}:\n{first}");
    }
    let tools: Value = serde_json::from_str(&std::fs::read_to_string(p.h.path("chat.tools.json")).unwrap()).unwrap();
    let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["list_findings", "get_finding", "get_section", "get_change", "propose_finding_edit", "propose_finding", "propose_ignore"]
    );
}

#[test]
fn the_thread_header_shows_the_exact_model_and_the_spend_summed_over_turns() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "a"}], [{"text": "b"}]]));
    let thread = p.pr_thread();

    p.ask(thread.id, "One?");
    p.ask(thread.id, "Two?");

    let t = p.pr_thread();
    assert_eq!(t.model_id.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(t.effort.as_deref(), Some("medium"));
    let tokens = t.tokens.unwrap();
    assert_eq!((tokens.input_tokens, tokens.output_tokens), (2000, 400));
    assert!((t.cost_estimate_usd.unwrap() - 0.02).abs() < 1e-9);
    let chat_spawns = p.h.claude_spawns().iter().filter(|s| s.argv.iter().any(|a| a == "mcp__chat")).count();
    assert_eq!(chat_spawns, 1, "the second message goes to the same session");
}

#[test]
fn the_chat_server_reads_findings_sections_and_changes_of_the_review() {
    let p = pr7();
    p.review();
    let f = p.app.review("PR_7").unwrap().unwrap().findings[0].id;
    p.chat_script(json!([[
        call("get_finding", json!({"finding_id": format!("f{f}")})),
        call("get_finding", json!({"finding_id": "f999"})),
        call("get_section", json!({"section_id": "s1"})),
        call("get_section", json!({"section_id": "s9"})),
        call("get_change", json!({"change_id": p.changes[0]})),
        call("get_change", json!({"change_id": "c0000000000"})),
    ]]));

    p.ask(p.pr_thread().id, "Explain.");

    let replies: Vec<(bool, String)> = std::fs::read_to_string(p.h.path("chat.mcp.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .map(|r| (r["error"] == true, r["text"].as_str().unwrap().to_owned()))
        .collect();
    let expect = [
        (false, "lib.rs calls begin without a use."),
        (true, "f999 is not a Finding"),
        (false, "Start calls the hook."),
        (true, "it has s1, s2"),
        (false, "+fn start() { begin(); }"),
        (true, "c0000000000 is not a Change"),
    ];
    assert_eq!(replies.len(), expect.len());
    for ((error, text), (want_error, want)) in replies.iter().zip(expect) {
        assert!(*error == want_error && text.contains(want), "expected {want:?} (error {want_error}), got {text:?}");
    }
}

#[test]
fn a_tool_outside_the_allow_list_is_quietly_denied_and_the_reply_goes_on() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"ask": "Bash", "input": {"command": "rm -rf /"}}, {"text": "I can only read."}]]));

    let streamed = p.ask(p.pr_thread().id, "Run the tests.");

    let permissions = std::fs::read_to_string(p.h.path("chat.permissions.jsonl")).unwrap();
    let answer: Value = serde_json::from_str(permissions.lines().next().unwrap()).unwrap();
    assert_eq!(answer["response"]["behavior"], "deny");
    assert!(answer["response"]["message"].as_str().unwrap().contains("read-only"));
    assert_eq!(said(&streamed).last().unwrap(), &("assistant".to_string(), "I can only read.".to_string()));
}

#[test]
fn stop_interrupts_the_reply_and_the_thread_takes_the_next_message() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "Thinking hard"}, {"wait_interrupt": true}], [{"text": "Short answer."}]]));
    let thread = p.pr_thread().id;
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::scope(|s| {
        let turn = s.spawn(|| {
            let tx = std::sync::Mutex::new(tx);
            p.app.send_message(thread, "Long question", &|m: &Message| drop(tx.lock().unwrap().send(m.text.clone())))
        });
        while rx.recv().unwrap() != "Thinking hard" {}
        assert!(p.pr_thread().running);
        assert!(p.app.busy(), "closing the window asks first");
        assert!(p.app.send_message(thread, "Another", &|_: &Message| {}).unwrap_err().contains("still replying"));
        p.app.stop_turn(thread).unwrap();
        turn.join().unwrap().unwrap();
    });

    assert!(!p.app.busy());
    assert_eq!(said(&p.app.messages(thread).unwrap()).last().unwrap(), &("note".to_string(), "Stopped.".to_string()));
    let streamed = p.ask(thread, "Then briefly?");
    assert_eq!(said(&streamed).last().unwrap(), &("assistant".to_string(), "Short answer.".to_string()));
}

#[test]
fn a_run_checks_out_the_worktree_only_once_no_chat_turn_on_the_pr_runs() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "Reading"}, {"wait_interrupt": true}]]));
    let thread = p.pr_thread().id;
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::scope(|s| {
        let turn = s.spawn(|| {
            let tx = std::sync::Mutex::new(tx);
            p.app.send_message(thread, "Q", &|m: &Message| drop(tx.lock().unwrap().send(m.text.clone())))
        });
        while rx.recv().unwrap() != "Reading" {}
        let spawns = p.h.claude_spawns().len();
        let run = s.spawn(|| p.app.run_review("PR_7", Some("opus"), Some("medium")));
        std::thread::sleep(std::time::Duration::from_millis(800));
        let during_turn = p.h.claude_spawns().len();
        p.app.stop_turn(thread).unwrap();
        assert_eq!(during_turn, spawns, "the Run's agent waits for the chat turn");
        turn.join().unwrap().unwrap();
        run.join().unwrap().unwrap();
        assert_eq!(p.h.claude_spawns().len(), spawns + 1);
    });
}

#[test]
fn deleting_the_review_ends_its_threads_and_their_sessions() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "Hi"}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "Hello");
    let socket = p.h.data_dir().join(format!("sockets/thread-{thread}.sock"));
    #[cfg(unix)] // a socket file; Windows uses a named pipe
    assert!(socket.exists());
    let file = cli_session_file(&p, &first_session(&p.h));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{}\n").unwrap();

    p.app.delete_review("PR_7").unwrap();

    assert!(!socket.exists(), "the session's ChatServer is gone");
    assert!(!file.exists(), "and the CLI's copy of the session (delete_pr ends chat the same way)");
    assert_eq!(p.app.threads("PR_7").unwrap_err(), "Generate a review to chat about it");
    assert!(p.app.messages(thread).unwrap().is_empty());
}

#[test]
fn a_refused_delete_while_the_review_updates_leaves_its_threads_resumable() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "Hi"}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "Hello");
    let file = cli_session_file(&p, &first_session(&p.h));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{}\n").unwrap();
    p.app.queue_review("PR_7", Some("opus"), Some("medium")).unwrap();

    assert!(p.app.delete_review("PR_7").unwrap_err().contains("wait for it to end"));

    assert!(file.exists(), "the CLI's copy of the session stays");
    #[cfg(unix)] // a socket file; Windows uses a named pipe
    assert!(p.h.data_dir().join(format!("sockets/thread-{thread}.sock")).exists(), "and the live session");
    assert_eq!(p.app.messages(thread).unwrap().len(), 2);
}

#[test]
fn the_chat_model_is_a_setting_overridable_per_thread() {
    let p = pr7();
    p.review();
    assert!(p.app.set_chat_default("sonnet", Some("max")).unwrap_err().contains("no effort level"));
    p.app.set_chat_default("opus", Some("low")).unwrap();
    let thread = p.pr_thread();
    assert_eq!((thread.model.as_str(), thread.effort.as_deref()), ("opus", Some("low")));

    p.app.set_thread_model(thread.id, "haiku", None).unwrap();
    p.chat_script(json!([[{"text": "Hi"}]]));
    p.ask(thread.id, "Hello");

    let t = p.pr_thread();
    assert_eq!((t.model.as_str(), t.model_id.as_deref()), ("haiku", Some("claude-haiku-5-5")));
    let argv = p.h.claude_spawns().last().unwrap().argv.join(" ");
    assert!(argv.contains("--model haiku") && !argv.contains("--effort"), "{argv}");
}

#[test]
fn changing_a_started_thread_s_model_resumes_its_conversation_on_the_new_model() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "First."}], [{"text": "Second."}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    let session = first_session(&p.h);
    assert!(p.app.set_thread_model(thread, "opus", Some("max")).unwrap_err().contains("effort"));

    p.app.set_thread_model(thread, "opus", Some("high")).unwrap();

    assert!(!p.h.data_dir().join(format!("sockets/thread-{thread}.sock")).exists(), "the live session ended");
    p.ask(thread, "Two?");
    let spawns = chat_spawns(&p.h);
    assert_eq!(spawns.len(), 2);
    let argv = spawns[1].argv.join(" ");
    assert!(argv.contains(&format!("--resume {session}")), "{argv}");
    assert!(argv.contains("--model opus") && argv.contains("--effort high"), "{argv}");
    let t = p.pr_thread();
    assert_eq!((t.model.as_str(), t.model_id.as_deref(), t.effort.as_deref()), ("opus", Some("claude-opus-5-5"), Some("high")));
    assert_eq!(p.app.messages(thread).unwrap().len(), 4, "the conversation carries on");
}

/// The `claude` spawns of chat sessions, in order.
fn chat_spawns(h: &Harness) -> Vec<support::Spawn> {
    h.claude_spawns().into_iter().filter(|s| s.argv.iter().any(|a| a == "mcp__chat")).collect()
}

/// `argv` without what differs per launch: the MCP config (its socket) and `--resume <id>`.
fn launch_flags(argv: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if a == "--resume" || a == "--mcp-config" {
            it.next();
        } else {
            out.push(a.clone());
        }
    }
    out
}

/// The session id the fake gave the first chat session: `chat-<its spawn number>`.
fn first_session(h: &Harness) -> String {
    let n = h.claude_spawns().iter().position(|s| s.argv.iter().any(|a| a == "mcp__chat")).unwrap();
    format!("chat-{}", n + 1)
}

fn minutes(h: &Harness, n: i64) {
    *h.now.lock().unwrap() += chrono::Duration::minutes(n);
}

fn first_sent(spawn: &support::Spawn) -> String {
    let sent: Value = serde_json::from_str(spawn.stdin.lines().next().unwrap()).unwrap();
    sent["message"]["content"].as_str().unwrap().to_owned()
}

#[test]
fn an_idle_session_ends_after_ten_minutes_and_the_next_message_resumes_it_with_the_same_flags() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "First."}], [{"text": "Second."}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    let socket = p.h.data_dir().join(format!("sockets/thread-{thread}.sock"));

    minutes(&p.h, 9);
    p.app.end_idle_chats();
    #[cfg(unix)] // a socket file; Windows uses a named pipe
    assert!(socket.exists(), "nine idle minutes keep the session");
    minutes(&p.h, 1);
    p.app.end_idle_chats();
    assert!(!socket.exists(), "ten idle minutes end it");

    let streamed = p.ask(thread, "Two?");

    assert_eq!(said(&streamed).last().unwrap(), &("assistant".to_string(), "Second.".to_string()));
    let spawns = chat_spawns(&p.h);
    assert_eq!(spawns.len(), 2);
    let resumed = spawns[1].argv.join(" ");
    assert!(resumed.ends_with(&format!("--resume {}", first_session(&p.h))), "{resumed}");
    assert_eq!(launch_flags(&spawns[1].argv), launch_flags(&spawns[0].argv), "the same flags");
    assert_eq!(first_sent(&spawns[1]), "Two?", "a resumed session already has the chat prompt");
}

#[test]
fn threads_survive_a_restart_and_resume_their_session() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "First."}], [{"text": "Second."}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    p.app.shutdown();
    drop(p.app);

    let app = p.h.app();
    assert_eq!(said(&app.messages(thread).unwrap()).len(), 2, "what was said is kept");
    let seen = std::sync::Mutex::new(Vec::new());
    app.send_message(thread, "Two?", &|m: &Message| seen.lock().unwrap().push(m.clone())).unwrap();

    assert_eq!(said(&seen.into_inner().unwrap()).last().unwrap(), &("assistant".to_string(), "Second.".to_string()));
    assert!(chat_spawns(&p.h)[1].argv.join(" ").ends_with(&format!("--resume {}", first_session(&p.h))));
    let t = app.threads("PR_7").unwrap().remove(0);
    assert!((t.cost_estimate_usd.unwrap() - 0.02).abs() < 1e-9, "the session's running total counts once: {t:?}");
}

#[test]
fn a_session_that_cannot_be_resumed_restarts_from_the_stored_messages() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "First."}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    p.app.leave_pr("PR_7");
    std::fs::write(p.h.path("fixtures/chat.resume_fails"), "").unwrap();
    // The fresh session plays the script from its first turn.
    p.chat_script(json!([[{"text": "Restored answer."}], [{"text": "Third."}]]));

    let streamed = p.ask(thread, "Two?");

    assert_eq!(
        said(&streamed),
        pairs(&[("user", "Two?"), ("note", "Conversation restored."), ("assistant", "Restored answer.")])
    );
    let spawns = chat_spawns(&p.h);
    assert_eq!(spawns.len(), 3, "the failed resume, then a fresh session");
    assert!(!spawns[2].argv.contains(&"--resume".to_string()));
    assert_eq!(launch_flags(&spawns[2].argv), launch_flags(&spawns[0].argv), "the same flags");
    let first = first_sent(&spawns[2]);
    for expected in ["acme/web#7", "conversation was restored", "User: One?", "You: First.", "Two?"] {
        assert!(first.contains(expected), "restored message lacks {expected:?}:\n{first}");
    }
    std::fs::remove_file(p.h.path("fixtures/chat.resume_fails")).unwrap();
    p.app.leave_pr("PR_7");
    let streamed = p.ask(thread, "Three?");
    assert_eq!(said(&streamed).last().unwrap(), &("assistant".to_string(), "Third.".to_string()), "the new session is kept");
}

#[test]
fn after_pushes_a_thread_shows_stale_stays_usable_and_tells_claude_the_worktree_moved() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "a"}], [{"text": "b"}], [{"text": "c"}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    let r = Remote { work: p.h.path("work/acme/web") };
    let old = support::remote::git(&r.work, &["rev-parse", "feature"]);
    r.commit(&[("src/a.rs", Some("fn a() {}\n"))]);
    r.commit(&[("src/b.rs", Some("fn b() {}\n"))]);
    r.push_pr(7, "feature");
    let new = support::remote::git(&r.work, &["rev-parse", "feature"]);
    assert_eq!(p.pr_thread().new_commits, 0, "pushes count once fetched");

    p.app.pr_diff("PR_7").unwrap(); // fetches the PR and moves its worktree to the new head

    assert_eq!(p.pr_thread().new_commits, 2);
    p.ask(thread, "Two?");
    let sent = chat_spawns(&p.h).pop().unwrap();
    let lines: Vec<Value> = sent.stdin.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let second = lines[1]["message"]["content"].as_str().unwrap();
    assert!(second.contains(&format!("worktree moved from {old} to {new}")) && second.ends_with("Two?"), "{second}");
    assert_eq!(said(&p.app.messages(thread).unwrap())[2], ("user".to_string(), "Two?".to_string()), "shown as typed");
    p.ask(thread, "Three?");
    let sent = chat_spawns(&p.h).pop().unwrap();
    let third: Value = serde_json::from_str(sent.stdin.lines().nth(2).unwrap()).unwrap();
    assert_eq!(third["message"]["content"], "Three?", "told once");
    assert_eq!(p.pr_thread().new_commits, 2, "still Stale against the head it started on");
}

#[test]
fn copy_terminal_command_forks_the_threads_session_from_its_worktree() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "a"}]]));
    let thread = p.pr_thread().id;
    assert!(p.app.thread_terminal_command(thread).unwrap_err().contains("no session yet"));
    p.ask(thread, "One?");

    let command = p.app.thread_terminal_command(thread).unwrap();

    let worktree = p.h.cache_dir().join("worktrees").join("acme/web").join("7");
    let (id, dir) = (first_session(&p.h), worktree.display());
    if cfg!(windows) {
        assert_eq!(command, format!("cd -LiteralPath '{dir}'; if ($?) {{ claude --resume '{id}' --fork-session }}"));
    } else {
        assert_eq!(command, format!("cd '{dir}' && claude --resume '{id}' --fork-session"));
    }
}

/// Where the CLI keeps a session started in PR #7's worktree.
fn cli_session_file(p: &Pr7, id: &str) -> std::path::PathBuf {
    let cwd = p.h.cache_dir().join("worktrees/acme/web/7");
    let dir: String = cwd.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    p.h.home().join(".claude/projects").join(dir).join(format!("{id}.jsonl"))
}

#[test]
fn deleting_a_thread_ends_its_session_and_forgets_it_but_applied_changes_stay() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "a"}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");
    let file = cli_session_file(&p, &first_session(&p.h));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{}\n").unwrap(); // what the CLI keeps for the session
    let finding = p.app.review("PR_7").unwrap().unwrap().findings[0].id;
    p.app.ignore_finding(finding).unwrap(); // stands in for an applied Proposal

    p.app.delete_thread(thread).unwrap();

    assert!(!p.h.data_dir().join(format!("sockets/thread-{thread}.sock")).exists());
    assert!(!file.exists(), "the CLI's copy of the session goes too");
    assert!(p.app.messages(thread).unwrap().is_empty());
    let fresh = p.pr_thread();
    assert!(!fresh.started && fresh.tokens.is_none(), "the PR Thread comes back empty");
    assert!(p.app.messages(fresh.id).unwrap().is_empty());
    assert_eq!(p.app.review("PR_7").unwrap().unwrap().findings[0].state, "ignored");
}

#[test]
fn leaving_the_pr_ends_its_idle_sessions() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "First."}], [{"text": "Second."}]]));
    let thread = p.pr_thread().id;
    p.ask(thread, "One?");

    p.app.leave_pr("PR_7");

    assert!(!p.h.data_dir().join(format!("sockets/thread-{thread}.sock")).exists());
    p.ask(thread, "Two?");
    assert!(chat_spawns(&p.h)[1].argv.join(" ").ends_with(&format!("--resume {}", first_session(&p.h))));
}

impl Pr7 {
    /// The Review's one Finding's id.
    fn finding(&self) -> i64 {
        self.app.review("PR_7").unwrap().unwrap().findings[0].id
    }

    /// Posts Finding `f` as a PR comment (fake gh accepts it), so it carries the Posted badge.
    fn post_as_comment(&self, f: i64) {
        let add = json!({ "data": { "addComment": { "commentEdge": { "node": { "id": "IC_1", "url": "https://github.com/acme/web/pull/7#issuecomment-1" } } } } });
        self.h.gh_fixture("comment-add", "addComment(", &add.to_string());
        let d = self.app.comment_draft("PR_7", Some(f)).unwrap();
        self.app.post_comment(d.id).unwrap();
    }

    /// Runs one turn in which the agent makes `calls`; returns the Thread and its Proposals.
    fn propose(&self, calls: Vec<Value>) -> (i64, Vec<Proposal>) {
        self.chat_script(json!([calls]));
        let thread = self.pr_thread().id;
        self.ask(thread, "Fix the Review.");
        (thread, self.app.proposals(thread).unwrap())
    }
}

fn three_proposals(f: i64) -> Vec<Value> {
    vec![
        call("propose_finding_edit", json!({"finding_id": format!("f{f}"), "severity": "must_fix",
            "title": "begin is undefined in lib.rs", "proposed_code": "use crate::new::begin;"})),
        call("propose_finding", json!({"kind": "improvement", "category": "tests",
            "anchor": {"file": "src/new.rs", "side": "new", "start_line": 1, "end_line": 1},
            "title": "begin has no test", "why": "Nothing calls begin in a test."})),
        call("propose_ignore", json!({"finding_id": format!("f{f}"), "reason": "The import is added in the next PR."})),
    ]
}

#[test]
fn the_chat_proposes_changes_that_wait_for_the_user() {
    let p = pr7();
    p.review();
    let f = p.finding();

    let (_, proposals) = p.propose(three_proposals(f));

    let got: Vec<(&str, Option<i64>, &str)> =
        proposals.iter().map(|x| (x.kind.as_str(), x.finding, x.outcome.as_str())).collect();
    assert_eq!(got, [("finding_edit", Some(f), "pending"), ("finding", None, "pending"), ("ignore", Some(f), "pending")]);
    assert_eq!(proposals[2].payload["reason"], "The import is added in the next PR.");
    let review = p.app.review("PR_7").unwrap().unwrap();
    assert_eq!(review.findings.len(), 1, "nothing changes until Applied");
    let x = &review.findings[0];
    assert_eq!((x.title.as_str(), x.state.as_str(), x.edited_via_chat), ("begin is not imported", "open", false));
}

#[test]
fn applying_proposals_changes_the_review_marked_edited_via_chat() {
    let p = pr7();
    p.review();
    let f = p.finding();
    let (thread, proposals) = p.propose(three_proposals(f));

    for x in &proposals {
        p.app.apply_proposal(x.id).unwrap();
    }

    let outcomes: Vec<String> = p.app.proposals(thread).unwrap().into_iter().map(|x| x.outcome).collect();
    assert_eq!(outcomes, ["applied", "applied", "applied"]);
    let review = p.app.review("PR_7").unwrap().unwrap();
    let [edited, added] = &review.findings[..] else { panic!("{:?}", review.findings) };
    assert_eq!(
        (edited.title.as_str(), edited.severity.as_deref(), edited.proposed_code.as_deref(), edited.why.as_str()),
        ("begin is undefined in lib.rs", Some("must_fix"), Some("use crate::new::begin;"), "lib.rs calls begin without a use."),
    );
    assert!(edited.edited_via_chat);
    assert_eq!((edited.state.as_str(), edited.ignore_reason.as_deref()), ("ignored", Some("The import is added in the next PR.")));
    assert_eq!((added.title.as_str(), added.kind.as_str(), added.category.as_str()), ("begin has no test", "improvement", "tests"));
    assert!(added.edited_via_chat && added.manual);
    assert!(p.app.apply_proposal(proposals[0].id).unwrap_err().contains("already applied"));
}

#[test]
fn discarding_a_proposal_leaves_the_review_as_it_was() {
    let p = pr7();
    p.review();
    let f = p.finding();
    let (thread, proposals) = p.propose(three_proposals(f));

    for x in &proposals {
        p.app.discard_proposal(x.id).unwrap();
    }

    let outcomes: Vec<String> = p.app.proposals(thread).unwrap().into_iter().map(|x| x.outcome).collect();
    assert_eq!(outcomes, ["discarded", "discarded", "discarded"]);
    let review = p.app.review("PR_7").unwrap().unwrap();
    assert_eq!(review.findings.len(), 1);
    let x = &review.findings[0];
    assert_eq!((x.title.as_str(), x.state.as_str(), x.edited_via_chat), ("begin is not imported", "open", false));
    assert!(p.app.apply_proposal(proposals[0].id).unwrap_err().contains("already discarded"));
}

#[test]
fn a_proposal_on_a_posted_finding_is_already_posted() {
    let p = pr7();
    p.review();
    let f = p.finding();
    p.post_as_comment(f);

    let (_, proposals) = p.propose(vec![call("propose_ignore", json!({"finding_id": format!("f{f}"), "reason": "Noise."}))]);

    assert!(proposals[0].posted);
    assert_eq!(p.app.apply_proposal(proposals[0].id).unwrap_err(), "Already posted");
    p.app.discard_proposal(proposals[0].id).unwrap();
}

#[test]
fn bad_proposals_are_refused_back_to_the_agent() {
    let p = pr7();
    p.review();
    let f = p.finding();

    let (_, proposals) = p.propose(vec![
        call("propose_ignore", json!({"finding_id": format!("f{f}")})),
        call("propose_ignore", json!({"finding_id": "f999", "reason": "x"})),
        call("propose_finding_edit", json!({"finding_id": format!("f{f}")})),
        call("propose_finding_edit", json!({"finding_id": format!("f{f}"), "kind": "improvement"})),
        call("propose_finding", json!({"kind": "problem", "severity": "must_fix", "category": "tests",
            "anchor": {"file": "README.md"}, "title": "t", "why": "w"})),
    ]);

    assert!(proposals.is_empty());
    let replies: Vec<Value> = std::fs::read_to_string(p.h.path("chat.mcp.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let expect = ["`reason` is required", "f999 is not a Finding", "Propose at least one change", "no severity", "not in this Review's diff"];
    assert_eq!(replies.len(), expect.len());
    for (r, want) in replies.iter().zip(expect) {
        assert!(r["error"] == true && r["text"].as_str().unwrap().contains(want), "expected {want:?}, got {r}");
    }
}

// Ask: every Finding, Section, Change and diff range opens its own grounded Thread.

#[test]
fn ask_on_a_finding_opens_its_thread_and_asking_again_reopens_it() {
    let p = pr7();
    p.review();
    let f = p.app.review("PR_7").unwrap().unwrap().findings[0].id.to_string();

    let t = p.app.ask("PR_7", "finding", &f).unwrap();

    assert_eq!((t.kind.as_str(), t.item.as_deref(), t.label.as_str()), ("finding", Some(f.as_str()), "begin is not imported"));
    assert_eq!((t.model.as_str(), t.started, t.resolved, t.earlier), ("sonnet", false, false, false));
    assert_eq!(p.app.ask("PR_7", "finding", &f).unwrap().id, t.id);
    let listed: Vec<(String, String)> = p.app.threads("PR_7").unwrap().into_iter().map(|t| (t.kind, t.label)).collect();
    assert_eq!(listed, pairs(&[("pr", "PR"), ("finding", "begin is not imported")]), "the PR Thread stays first");
    assert!(p.app.ask("PR_7", "finding", "999").unwrap_err().contains("not a Finding"));
    assert!(p.app.ask("PR_7", "commit", "x").unwrap_err().contains("Ask"));
}

/// The chat prompt the Thread's session started with (its first stdin message).
fn first_prompt(p: &Pr7) -> String {
    let spawn = p.h.claude_spawns().into_iter().last().unwrap();
    let first: Value = serde_json::from_str(spawn.stdin.lines().next().unwrap()).unwrap();
    first["message"]["content"].as_str().unwrap().to_owned()
}

fn assert_has(prompt: &str, parts: &[&str]) {
    for part in parts {
        assert!(prompt.contains(part), "prompt lacks {part:?}:\n{prompt}");
    }
}

#[test]
fn a_finding_thread_is_grounded_in_the_finding_its_changes_its_section_and_the_pr_summary() {
    let p = pr7();
    p.review();
    let f = p.app.review("PR_7").unwrap().unwrap().findings[0].id;
    p.chat_script(json!([[{"text": "Yes."}]]));
    let t = p.app.ask("PR_7", "finding", &f.to_string()).unwrap();

    p.ask(t.id, "Is this real?");

    let prompt = first_prompt(&p);
    assert_has(&prompt, &[
        "This Thread is about one finding of the Review",
        &format!("f{f}"),
        "begin is not imported",
        "lib.rs calls begin without a use.",
        "src/lib.rs:1-1",
        "<section>\nStart calls the hook.",
        &format!("<changes>\n{}", p.changes[0]),
        "+fn start() { begin(); }",
        "Adds a begin hook that start calls.",
        "Is this real?",
    ]);
    assert!(!prompt.contains("pub fn begin"), "only the Finding's own Change: {prompt}");
}

#[test]
fn section_change_and_range_threads_carry_their_item_and_its_code() {
    let p = pr7();
    p.review();
    p.chat_script(json!([[{"text": "a"}], [{"text": "b"}], [{"text": "c"}]]));

    let section = p.app.ask("PR_7", "section", "s2").unwrap();
    assert_eq!(section.label, "New file");
    p.ask(section.id, "What is this?");
    let prompt = first_prompt(&p);
    assert_has(&prompt, &["one section of the Review", "**New file**", "Adds begin.", "+pub fn begin() {}"]);
    assert!(!prompt.contains("<section>\n"), "a Section's explanation is already its item: {prompt}");

    let change = p.app.ask("PR_7", "change", &p.changes[1]).unwrap();
    assert_eq!(change.label, "src/new.rs:1-1");
    p.ask(change.id, "Why?");
    assert_has(&first_prompt(&p), &["one change of the Review", &p.changes[1], "Wires the hook.", "<section>\nAdds begin.", "+pub fn begin() {}"]);

    let range = p.app.ask("PR_7", "range", "src/lib.rs:1-1").unwrap();
    assert_eq!(range.label, "src/lib.rs:1-1");
    p.ask(range.id, "Safe?");
    let prompt = first_prompt(&p);
    assert_has(&prompt, &["one diff range of the Review", "src/lib.rs:1-1", "<section>\nStart calls the hook.", "+fn start() { begin(); }"]);
    assert!(!prompt.contains("pub fn begin"), "{prompt}");
}

#[test]
fn a_diff_range_always_starts_a_new_thread_while_sections_and_changes_reopen() {
    let p = pr7();
    p.review();

    let a = p.app.ask("PR_7", "range", "src/lib.rs:1-1").unwrap();
    let b = p.app.ask("PR_7", "range", "src/lib.rs:1-1").unwrap();
    let old = p.app.ask("PR_7", "range", "src/lib.rs:1-1 (old)").unwrap();

    assert_ne!(a.id, b.id);
    assert_eq!(old.label, "src/lib.rs:1-1 (old)");
    assert_eq!(p.app.ask("PR_7", "section", "s1").unwrap().id, p.app.ask("PR_7", "section", "s1").unwrap().id);
    assert_eq!(p.app.ask("PR_7", "change", &p.changes[0]).unwrap().id, p.app.ask("PR_7", "change", &p.changes[0]).unwrap().id);
    for (kind, item, why) in [
        ("range", "src/lib.rs:3-1", "file:start-end"),
        ("range", "src/other.rs:1-2", "not in this Review's diff"),
        ("section", "s9", "not a section"),
        ("change", "c0000000000", "not a change"),
    ] {
        let err = p.app.ask("PR_7", kind, item).unwrap_err();
        assert!(err.contains(why), "{kind} {item}: {err}");
    }
}

#[test]
fn a_finding_thread_follows_it_across_reruns_while_section_threads_stay_with_their_version() {
    let p = pr7();
    p.review();
    let f = p.app.review("PR_7").unwrap().unwrap().findings[0].id;
    let finding = p.app.ask("PR_7", "finding", &f.to_string()).unwrap();
    let section = p.app.ask("PR_7", "section", "s1").unwrap();

    p.rerun(&[(f, "still_open")]);
    let copy = p.app.review("PR_7").unwrap().unwrap().findings[0].id;
    assert_ne!(copy, f);

    let again = p.app.ask("PR_7", "finding", &copy.to_string()).unwrap();
    assert_eq!(again.id, finding.id, "the Finding's copy reopens its Thread");
    assert_eq!((again.item, again.resolved, again.earlier), (Some(copy.to_string()), false, false));
    let new_section = p.app.ask("PR_7", "section", "s1").unwrap();
    assert_ne!(new_section.id, section.id, "the new version's Section gets its own Thread");
    let listed: Vec<(i64, bool)> = p.app.threads("PR_7").unwrap().iter().map(|t| (t.id, t.earlier)).collect();
    assert!(listed.contains(&(section.id, true)) && listed.contains(&(new_section.id, false)), "{listed:?}");

    p.rerun(&[(copy, "resolved")]);
    let t = p.app.threads("PR_7").unwrap().into_iter().find(|t| t.id == finding.id).unwrap();
    assert!(t.resolved, "a resolved Finding's Thread shows Resolved");
    assert_eq!(t.label, "begin is not imported");
}
