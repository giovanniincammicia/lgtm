//! Thin Tauri shell: environment setup, the window, and commands that wrap `App`.
// A release build on Windows opens no console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, sync::Arc};

use lgtm_core::{
    Account, App, AppConfig, AutoReviewCost, Check, CloneProposal, CommentDraft, DraftEdit, FailingCheck, FindingEdit, Inbox, IssueDraft, Model,
    ModelChoice, NewFinding,
    PendingRepo, PickerRepo, PostDraft, PrDiff, Progress, Project, Prompt, Repo, Review, RowReview, Run, Tour,
};
use tauri::{Emitter, Manager, RunEvent, State, WindowEvent};

mod update;

#[tauri::command]
async fn doctor(app: State<'_, Arc<App>>) -> Result<Vec<Check>, String> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || app.doctor())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn gh_checks(app: State<'_, Arc<App>>) -> Result<Vec<Check>, String> {
    blocking(app, |a| Ok(a.gh_checks())).await
}

#[tauri::command]
async fn claude_checks(app: State<'_, Arc<App>>) -> Result<Vec<Check>, String> {
    blocking(app, |a| Ok(a.claude_checks())).await
}

#[tauri::command]
fn first_launch(app: State<'_, Arc<App>>) -> Result<bool, String> {
    app.first_launch()
}

#[tauri::command]
fn finish_setup(app: State<'_, Arc<App>>) -> Result<(), String> {
    app.finish_setup()
}

#[tauri::command]
fn dismissed_hints(app: State<'_, Arc<App>>) -> Result<Vec<String>, String> {
    app.dismissed_hints()
}

#[tauri::command]
fn dismiss_hint(app: State<'_, Arc<App>>, name: String) -> Result<(), String> {
    app.dismiss_hint(&name)
}

#[tauri::command]
fn reset_hints(app: State<'_, Arc<App>>) -> Result<(), String> {
    app.reset_hints()
}

#[tauri::command]
fn first_project_notice(app: State<'_, Arc<App>>) -> Result<Vec<String>, String> {
    app.first_project_notice()
}

#[tauri::command]
fn dismiss_first_project_notice(app: State<'_, Arc<App>>) -> Result<(), String> {
    app.dismiss_first_project_notice()
}

/// Runs `f` off the async runtime: most `App` calls spawn `gh`.
async fn blocking<T: Send + 'static>(
    app: State<'_, Arc<App>>,
    f: impl FnOnce(&App) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn accounts(app: State<'_, Arc<App>>) -> Result<Vec<Account>, String> {
    blocking(app, App::accounts).await
}

#[tauri::command]
async fn projects(app: State<'_, Arc<App>>) -> Result<Vec<Project>, String> {
    blocking(app, App::projects).await
}

#[tauri::command]
async fn create_project(app: State<'_, Arc<App>>, name: String, account: String) -> Result<i64, String> {
    blocking(app, move |a| a.create_project(&name, &account)).await
}

#[tauri::command]
async fn rename_project(app: State<'_, Arc<App>>, id: i64, name: String) -> Result<(), String> {
    blocking(app, move |a| a.rename_project(id, &name)).await
}

#[tauri::command]
async fn set_project_account(app: State<'_, Arc<App>>, id: i64, account: String) -> Result<(), String> {
    blocking(app, move |a| a.set_project_account(id, &account)).await
}

#[tauri::command]
async fn delete_project(app: State<'_, Arc<App>>, id: i64) -> Result<(), String> {
    blocking(app, move |a| a.delete_project(id)).await
}

#[tauri::command]
async fn repos(app: State<'_, Arc<App>>) -> Result<Vec<Repo>, String> {
    blocking(app, App::repos).await
}

#[tauri::command]
async fn repo_picker(app: State<'_, Arc<App>>, project: i64) -> Result<Vec<PickerRepo>, String> {
    blocking(app, move |a| a.repo_picker(project)).await
}

#[tauri::command]
async fn add_repo(app: State<'_, Arc<App>>, project: i64, name: String) -> Result<(), String> {
    blocking(app, move |a| a.add_repo(project, &name)).await
}

#[tauri::command]
async fn move_repo(app: State<'_, Arc<App>>, name: String, project: Option<i64>) -> Result<(), String> {
    blocking(app, move |a| a.move_repo(&name, project)).await
}

#[tauri::command]
fn set_repo_auto_review(app: State<'_, Arc<App>>, name: String, on: bool) -> Result<(), String> {
    app.set_repo_auto_review(&name, on)
}

#[tauri::command]
fn subscription_guard(app: State<'_, Arc<App>>) -> Result<u32, String> {
    app.subscription_guard()
}

#[tauri::command]
fn set_subscription_guard(app: State<'_, Arc<App>>, percent: u32) -> Result<(), String> {
    app.set_subscription_guard(percent)
}

#[tauri::command]
fn repos_folders(app: State<'_, Arc<App>>) -> Result<Vec<PathBuf>, String> {
    app.repos_folders()
}

#[tauri::command]
fn set_repos_folders(app: State<'_, Arc<App>>, roots: Vec<PathBuf>) -> Result<(), String> {
    app.set_repos_folders(&roots)
}

#[tauri::command]
async fn clone_proposals(app: State<'_, Arc<App>>) -> Result<Vec<CloneProposal>, String> {
    blocking(app, App::clone_proposals).await
}

#[tauri::command]
async fn link_clone(app: State<'_, Arc<App>>, name: String, path: PathBuf) -> Result<(), String> {
    blocking(app, move |a| a.link_clone(&name, &path)).await
}

#[tauri::command]
async fn add_local_repo(app: State<'_, Arc<App>>, path: PathBuf) -> Result<String, String> {
    blocking(app, move |a| a.add_local_repo(&path)).await
}

#[tauri::command]
async fn untrack_repo(app: State<'_, Arc<App>>, name: String) -> Result<(), String> {
    blocking(app, move |a| a.untrack_repo(&name)).await
}

#[tauri::command]
async fn pending_setups(app: State<'_, Arc<App>>) -> Result<Vec<PendingRepo>, String> {
    blocking(app, App::pending_setups).await
}

#[tauri::command]
async fn set_up_repo(
    app: State<'_, Arc<App>>,
    name: String,
    project: Option<i64>,
    clone: Option<PathBuf>,
    auto_review: bool,
) -> Result<(), String> {
    blocking(app, move |a| a.set_up_repo(&name, project, clone.as_deref(), auto_review)).await
}

#[tauri::command]
async fn skip_repo_setup(app: State<'_, Arc<App>>, name: String) -> Result<(), String> {
    blocking(app, move |a| a.skip_repo_setup(&name)).await
}

#[tauri::command]
async fn repo_accounts(app: State<'_, Arc<App>>, name: String) -> Result<Vec<String>, String> {
    blocking(app, move |a| a.repo_accounts(&name)).await
}

#[tauri::command]
async fn auto_review_cost(app: State<'_, Arc<App>>) -> Result<AutoReviewCost, String> {
    blocking(app, App::auto_review_cost).await
}

#[tauri::command]
async fn clear_cache(app: State<'_, Arc<App>>) -> Result<(), String> {
    blocking(app, App::clear_cache).await
}

#[tauri::command]
async fn inbox(app: State<'_, Arc<App>>) -> Result<Inbox, String> {
    blocking(app, App::inbox).await
}

#[tauri::command]
async fn poll_inbox(app: State<'_, Arc<App>>) -> Result<Inbox, String> {
    blocking(app, App::poll_inbox).await
}

#[tauri::command]
async fn select_project(app: State<'_, Arc<App>>, project: Option<i64>) -> Result<(), String> {
    blocking(app, move |a| a.select_project(project)).await
}

#[tauri::command]
async fn set_poll_minutes(app: State<'_, Arc<App>>, minutes: u32) -> Result<(), String> {
    blocking(app, move |a| a.set_poll_minutes(minutes)).await
}

#[tauri::command]
fn large_diff_lines(app: State<'_, Arc<App>>) -> Result<u64, String> {
    app.large_diff_lines()
}

#[tauri::command]
fn set_large_diff_lines(app: State<'_, Arc<App>>, lines: u64) -> Result<(), String> {
    app.set_large_diff_lines(lines)
}

#[tauri::command]
async fn pr_diff(app: State<'_, Arc<App>>, id: String) -> Result<PrDiff, String> {
    blocking(app, move |a| a.pr_diff(&id)).await
}

/// Queues a manual Review of the PR ahead of automatic ones; the default model and effort
/// when None. The queue worker runs it and emits `runs-changed` as it starts and ends.
#[tauri::command]
async fn queue_review(
    app: State<'_, Arc<App>>,
    id: String,
    model: Option<String>,
    effort: Option<String>,
) -> Result<i64, String> {
    blocking(app, move |a| a.queue_review(&id, model.as_deref(), effort.as_deref())).await
}

/// The models and effort levels the installed `claude` offers (for the Review button).
#[tauri::command]
async fn models(app: State<'_, Arc<App>>) -> Result<Vec<Model>, String> {
    blocking(app, App::models).await
}

#[tauri::command]
async fn review_model(app: State<'_, Arc<App>>) -> Result<ModelChoice, String> {
    blocking(app, App::review_model).await
}

#[tauri::command]
fn set_review_model(app: State<'_, Arc<App>>, model: String, effort: Option<String>) -> Result<(), String> {
    app.set_review_model(&model, effort.as_deref())
}

#[tauri::command]
fn run(app: State<'_, Arc<App>>, run: i64) -> Result<Option<Run>, String> {
    app.run(run)
}

/// A Run's progress timeline so far; the page polls it while the Run works.
#[tauri::command]
fn run_progress(app: State<'_, Arc<App>>, run: i64) -> Result<Vec<Progress>, String> {
    app.run_progress(run)
}

#[tauri::command]
fn run_prompt(app: State<'_, Arc<App>>, run: i64) -> Result<Option<String>, String> {
    app.run_prompt(run)
}

#[tauri::command]
fn review_state(app: State<'_, Arc<App>>, id: String) -> Result<Option<RowReview>, String> {
    app.review_state(&id)
}

#[tauri::command]
fn cancel_run(app: State<'_, Arc<App>>, run: i64) -> Result<(), String> {
    app.cancel_run(run)
}

#[tauri::command]
fn stop_run(app: State<'_, Arc<App>>, run: i64) -> Result<(), String> {
    app.stop_run(run)
}

#[tauri::command]
fn run_timeout_minutes(app: State<'_, Arc<App>>) -> Result<f64, String> {
    app.run_timeout_minutes()
}

#[tauri::command]
fn set_run_timeout_minutes(app: State<'_, Arc<App>>, minutes: u32) -> Result<(), String> {
    app.set_run_timeout_minutes(minutes)
}

#[tauri::command]
fn check_updates(app: State<'_, Arc<App>>) -> Result<bool, String> {
    app.check_updates()
}

#[tauri::command]
fn set_check_updates(app: State<'_, Arc<App>>, on: bool) -> Result<(), String> {
    app.set_check_updates(on)
}

#[tauri::command]
async fn update_notice(app: State<'_, Arc<App>>, handle: tauri::AppHandle) -> Result<Option<update::UpdateNotice>, String> {
    update::notice(&handle, app.check_updates()?, update::package_install()).await
}

#[tauri::command]
async fn install_update(handle: tauri::AppHandle) -> Result<(), String> {
    update::install(&handle).await
}

/// Quits after the user confirmed closing while a Run was in progress.
#[tauri::command]
fn quit(handle: tauri::AppHandle) {
    handle.exit(0);
}

#[tauri::command]
async fn review(app: State<'_, Arc<App>>, id: String) -> Result<Option<Review>, String> {
    blocking(app, move |a| a.review(&id)).await
}

/// The PR's ended Runs, oldest first: the workspace's timeline.
#[tauri::command]
fn runs(app: State<'_, Arc<App>>, id: String) -> Result<Vec<Run>, String> {
    app.runs(&id)
}

/// The PR's Review as an earlier (or failed) Run left it, read-only.
#[tauri::command]
async fn review_at(app: State<'_, Arc<App>>, id: String, run: i64) -> Result<Option<Review>, String> {
    blocking(app, move |a| a.review_at(&id, run)).await
}

/// The diff a Run reviewed, from the commits it saved.
#[tauri::command]
async fn run_diff(app: State<'_, Arc<App>>, id: String, run: i64) -> Result<PrDiff, String> {
    blocking(app, move |a| a.run_diff(&id, run)).await
}

/// Opens a page of the Review's tour and marks it visited.
#[tauri::command]
fn visit(app: State<'_, Arc<App>>, id: String, page: String) -> Result<Tour, String> {
    app.visit(&id, &page)
}

#[tauri::command]
fn ignore_finding(app: State<'_, Arc<App>>, finding: i64) -> Result<(), String> {
    app.ignore_finding(finding)
}

#[tauri::command]
fn reopen_finding(app: State<'_, Arc<App>>, finding: i64) -> Result<(), String> {
    app.reopen_finding(finding)
}

#[tauri::command]
fn edit_finding(app: State<'_, Arc<App>>, finding: i64, edit: FindingEdit) -> Result<(), String> {
    app.edit_finding(finding, &edit)
}

#[tauri::command]
fn add_finding(app: State<'_, Arc<App>>, id: String, finding: NewFinding) -> Result<i64, String> {
    app.add_finding(&id, &finding)
}

#[tauri::command]
async fn post_draft(app: State<'_, Arc<App>>, id: String) -> Result<PostDraft, String> {
    blocking(app, move |a| a.post_draft(&id)).await
}

#[tauri::command]
fn save_post_draft(app: State<'_, Arc<App>>, draft: i64, edit: DraftEdit) -> Result<(), String> {
    app.save_post_draft(draft, &edit)
}

/// The only way a review reaches GitHub: by the id of a stored, previewed draft.
#[tauri::command]
async fn post_review(app: State<'_, Arc<App>>, draft: i64) -> Result<String, String> {
    blocking(app, move |a| a.post_review(draft)).await
}

/// Deletes only the pending review a failed post of this draft left (the user's click).
#[tauri::command]
async fn delete_pending_review(app: State<'_, Arc<App>>, draft: i64) -> Result<(), String> {
    blocking(app, move |a| a.delete_pending_review(draft)).await
}

#[tauri::command]
fn review_markdown(app: State<'_, Arc<App>>, id: String, finding: Option<i64>) -> Result<String, String> {
    app.review_markdown(&id, finding)
}

#[tauri::command]
fn comment_draft(app: State<'_, Arc<App>>, id: String, finding: Option<i64>) -> Result<CommentDraft, String> {
    app.comment_draft(&id, finding)
}

#[tauri::command]
fn save_comment_draft(app: State<'_, Arc<App>>, draft: i64, body: String) -> Result<(), String> {
    app.save_comment_draft(draft, &body)
}

/// The only way a PR comment reaches GitHub: by the id of a stored, previewed draft.
#[tauri::command]
async fn post_comment(app: State<'_, Arc<App>>, draft: i64) -> Result<String, String> {
    blocking(app, move |a| a.post_comment(draft)).await
}

#[tauri::command]
fn issue_draft(app: State<'_, Arc<App>>, finding: i64) -> Result<IssueDraft, String> {
    app.issue_draft(finding)
}

#[tauri::command]
fn save_issue_draft(app: State<'_, Arc<App>>, draft: i64, title: String, body: String) -> Result<(), String> {
    app.save_issue_draft(draft, &title, &body)
}

/// The only way an Issue reaches GitHub: by the id of a stored, previewed draft.
#[tauri::command]
async fn create_issue(app: State<'_, Arc<App>>, draft: i64) -> Result<lgtm_core::CreatedIssue, String> {
    blocking(app, move |a| a.create_issue(draft)).await
}

/// The name of the Lane a Finding's Issue sits in now, read live for its badge.
#[tauri::command]
async fn issue_lane(app: State<'_, Arc<App>>, finding: i64) -> Result<String, String> {
    blocking(app, move |a| a.issue_lane(finding)).await
}

/// Which posted review threads are resolved on GitHub, read live for the Posted badges.
#[tauri::command]
async fn resolved_on_github(app: State<'_, Arc<App>>, id: String) -> Result<Vec<String>, String> {
    blocking(app, move |a| a.resolved_on_github(&id)).await
}

#[tauri::command]
fn remove_posted_badge(app: State<'_, Arc<App>>, finding: i64) -> Result<(), String> {
    app.remove_posted_badge(finding)
}

#[tauri::command]
fn delete_review(app: State<'_, Arc<App>>, id: String) -> Result<(), String> {
    app.delete_review(&id)
}

#[tauri::command]
async fn pr_file(app: State<'_, Arc<App>>, id: String, commit: String, path: String) -> Result<Option<String>, String> {
    blocking(app, move |a| a.pr_file(&id, &commit, &path)).await
}

#[tauri::command]
async fn failing_checks(app: State<'_, Arc<App>>, pr: String) -> Result<Vec<FailingCheck>, String> {
    blocking(app, move |a| a.failing_checks(&pr)).await
}

#[tauri::command]
async fn open_on_github(app: State<'_, Arc<App>>, pr: String) -> Result<(), String> {
    blocking(app, move |a| a.open_on_github(&pr)).await
}

/// Opens a github.com page (e.g. a ghost Stack row whose PR isn't in the Inbox).
#[tauri::command]
async fn open_url(app: State<'_, Arc<App>>, url: String) -> Result<(), String> {
    blocking(app, move |a| a.open_url(&url)).await
}

/// Opens the NOTICE and licence files bundled with the app.
#[tauri::command]
async fn open_licences(handle: tauri::AppHandle, app: State<'_, Arc<App>>) -> Result<(), String> {
    let dir = handle.path().resource_dir().map_err(|e| e.to_string())?;
    blocking(app, move |a| a.open_licences(&dir)).await
}

#[tauri::command]
async fn linked_issues(app: State<'_, Arc<App>>, id: String) -> Result<Vec<lgtm_core::ClosingIssue>, String> {
    blocking(app, move |a| a.linked_issues(&id)).await
}

#[tauri::command]
async fn issue_peek(
    app: State<'_, Arc<App>>,
    id: String,
    repo: String,
    number: u64,
) -> Result<lgtm_core::IssuePeek, String> {
    blocking(app, move |a| a.issue_peek(&id, &repo, number)).await
}

#[tauri::command]
async fn issues(app: State<'_, Arc<App>>, project: i64) -> Result<lgtm_core::IssuesView, String> {
    blocking(app, move |a| a.issues(project)).await
}

/// The global Lanes (project None) or a Project's override (None: it uses the global list).
#[tauri::command]
fn lanes(app: State<'_, Arc<App>>, project: Option<i64>) -> Result<Option<Vec<String>>, String> {
    app.lanes(project)
}

#[tauri::command]
fn set_lanes(app: State<'_, Arc<App>>, project: Option<i64>, lanes: Option<Vec<String>>) -> Result<(), String> {
    app.set_lanes(project, lanes)
}

#[tauri::command]
async fn triage(app: State<'_, Arc<App>>, repo: String, issue: Option<u64>) -> Result<lgtm_core::Launch, String> {
    blocking(app, move |a| a.triage(&repo, issue)).await
}

#[tauri::command]
fn triage_command(app: State<'_, Arc<App>>, repo: String, issue: Option<u64>) -> Result<String, String> {
    app.triage_command(&repo, issue)
}

#[tauri::command]
fn triage_target(app: State<'_, Arc<App>>) -> Result<String, String> {
    app.triage_target()
}

#[tauri::command]
fn set_triage_target(app: State<'_, Arc<App>>, target: String) -> Result<(), String> {
    app.set_triage_target(&target)
}

#[tauri::command]
fn after_create_issue(app: State<'_, Arc<App>>) -> Result<String, String> {
    app.after_create_issue()
}

#[tauri::command]
fn set_after_create_issue(app: State<'_, Arc<App>>, then: String) -> Result<(), String> {
    app.set_after_create_issue(&then)
}

#[tauri::command]
async fn project_issue_peek(
    app: State<'_, Arc<App>>,
    project: i64,
    repo: String,
    number: u64,
) -> Result<lgtm_core::IssuePeek, String> {
    blocking(app, move |a| a.project_issue_peek(project, &repo, number)).await
}

#[tauri::command]
fn pr_stack(app: State<'_, Arc<App>>, id: String) -> Result<lgtm_core::StackLine, String> {
    app.pr_stack(&id)
}

#[tauri::command]
fn viewed_files(app: State<'_, Arc<App>>, id: String, head: String) -> Result<Vec<String>, String> {
    app.viewed_files(&id, &head)
}

#[tauri::command]
fn set_viewed(app: State<'_, Arc<App>>, id: String, head: String, file: String, viewed: bool) -> Result<(), String> {
    app.set_viewed(&id, &head, &file, viewed)
}

#[tauri::command]
fn editor_command(app: State<'_, Arc<App>>) -> Result<Option<String>, String> {
    app.editor_command()
}

#[tauri::command]
fn set_editor_command(app: State<'_, Arc<App>>, command: String) -> Result<(), String> {
    app.set_editor_command(&command)
}

#[tauri::command]
async fn open_in_editor(app: State<'_, Arc<App>>, id: String, file: String, line: u64) -> Result<(), String> {
    blocking(app, move |a| a.open_in_editor(&id, &file, line)).await
}

#[tauri::command]
fn prompt(app: State<'_, Arc<App>>, name: String) -> Result<Prompt, String> {
    app.prompt(&name)
}

#[tauri::command]
fn default_prompt(app: State<'_, Arc<App>>, name: String) -> Result<String, String> {
    app.default_prompt(&name)
}

/// Returns the variables the default uses that the saved template dropped.
#[tauri::command]
fn save_prompt(app: State<'_, Arc<App>>, name: String, template: String) -> Result<Vec<String>, String> {
    app.save_prompt(&name, &template)
}

#[tauri::command]
fn reset_prompt(app: State<'_, Arc<App>>, name: String) -> Result<(), String> {
    app.reset_prompt(&name)
}

#[tauri::command]
fn dismiss_default_changed(app: State<'_, Arc<App>>, name: String) -> Result<(), String> {
    app.dismiss_default_changed(&name)
}

#[tauri::command]
async fn preview_prompt(app: State<'_, Arc<App>>, name: String, template: String, id: String) -> Result<String, String> {
    blocking(app, move |a| a.preview_prompt(&name, &template, &id)).await
}

#[tauri::command]
fn chat_default(app: State<'_, Arc<App>>) -> Result<lgtm_core::ModelChoice, String> {
    app.chat_default()
}

#[tauri::command]
async fn set_chat_default(app: State<'_, Arc<App>>, model: String, effort: Option<String>) -> Result<(), String> {
    blocking(app, move |a| a.set_chat_default(&model, effort.as_deref())).await
}

/// The PR's Threads, its PR Thread first; errs "Generate a review to chat about it" without a Review.
#[tauri::command]
fn threads(app: State<'_, Arc<App>>, id: String) -> Result<Vec<lgtm_core::Thread>, String> {
    app.threads(&id)
}

/// Opens the Thread about a Finding, Section, Change or diff range (`kind`, `item`).
#[tauri::command]
fn ask(app: State<'_, Arc<App>>, id: String, kind: String, item: String) -> Result<lgtm_core::Thread, String> {
    app.ask(&id, &kind, &item)
}

#[tauri::command]
fn messages(app: State<'_, Arc<App>>, thread: i64) -> Result<Vec<lgtm_core::Message>, String> {
    app.messages(thread)
}

#[tauri::command]
fn proposals(app: State<'_, Arc<App>>, thread: i64) -> Result<Vec<lgtm_core::Proposal>, String> {
    app.proposals(thread)
}

#[tauri::command]
fn apply_proposal(app: State<'_, Arc<App>>, proposal: i64) -> Result<(), String> {
    app.apply_proposal(proposal)
}

#[tauri::command]
fn discard_proposal(app: State<'_, Arc<App>>, proposal: i64) -> Result<(), String> {
    app.discard_proposal(proposal)
}

#[tauri::command]
async fn set_thread_model(app: State<'_, Arc<App>>, thread: i64, model: String, effort: Option<String>) -> Result<(), String> {
    blocking(app, move |a| a.set_thread_model(thread, &model, effort.as_deref())).await
}

/// Sends a message and resolves when the reply ends; each message is emitted as
/// `chat-message` [thread, message] as it arrives.
#[tauri::command]
async fn send_message(app: State<'_, Arc<App>>, handle: tauri::AppHandle, thread: i64, text: String) -> Result<(), String> {
    blocking(app, move |a| {
        a.send_message(thread, &text, &|m| {
            let _ = handle.emit("chat-message", (thread, m));
        })
    })
    .await
}

#[tauri::command]
fn stop_turn(app: State<'_, Arc<App>>, thread: i64) -> Result<(), String> {
    app.stop_turn(thread)
}

/// Deletes a Thread; what its applied Proposals changed stays.
#[tauri::command]
async fn delete_thread(app: State<'_, Arc<App>>, thread: i64) -> Result<(), String> {
    blocking(app, move |a| a.delete_thread(thread)).await
}

/// `claude --resume <id> --fork-session`, run from the Thread's worktree.
#[tauri::command]
fn thread_terminal_command(app: State<'_, Arc<App>>, thread: i64) -> Result<String, String> {
    app.thread_terminal_command(thread)
}

/// The workspace closed PR `id`: its idle Thread sessions end.
#[tauri::command]
fn leave_pr(app: State<'_, Arc<App>>, id: String) {
    app.leave_pr(&id)
}

fn main() {
    // A Run's agent starts this binary as its MCP server: relay stdio to the app's socket,
    // before any window or single-instance check.
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, socket] = &args[..]
        && flag == "--mcp-relay"
    {
        if let Err(e) = lgtm_core::mcp_relay(socket) {
            eprintln!("mcp relay: {e}");
            std::process::exit(1);
        }
        return;
    }

    // NVIDIA + WebKitGTK's DMABUF renderer aborts at startup; must be set before GTK init.
    // SAFETY: single-threaded here, before Tauri or any other thread starts.
    #[cfg(target_os = "linux")]
    unsafe {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1")
    };

    tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running window and exits
        // before it touches the database.
        .plugin(tauri_plugin_single_instance::init(|handle, _args, _cwd| {
            if let Some(window) = handle.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        // Used only through the app's own update commands; the page gets no updater permission.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|handle| {
            let (path, path_source, login_shell_failure) = lgtm_core::app_path();
            let app = App::new(AppConfig {
                data_dir: lgtm_core::data_dir(),
                log_dir: lgtm_core::log_dir(),
                cache_dir: lgtm_core::cache_dir(),
                config_dir: lgtm_core::config_dir(),
                home: lgtm_core::home_dir(),
                path,
                path_source,
                login_shell_failure,
                clock: Arc::new(chrono::Utc::now),
                anthropic_api_key: std::env::var_os("ANTHROPIC_API_KEY").is_some_and(|k| !k.is_empty()),
                github_git: "https://github.com/".into(),
                mcp_relay: vec![
                    std::env::current_exe()?.to_string_lossy().into_owned(),
                    "--mcp-relay".into(),
                ],
            })?;
            let app = Arc::new(app);
            handle.manage(app.clone());
            // The Run queue's one worker, for the app's lifetime.
            let events = handle.handle().clone();
            let chats = app.clone();
            std::thread::spawn(move || app.work_queue(&|| drop(events.emit("runs-changed", ()))));
            // Idle Thread sessions end after 10 minutes; checked each minute.
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
                chats.end_idle_chats();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            doctor,
            gh_checks,
            claude_checks,
            first_launch,
            finish_setup,
            dismissed_hints,
            dismiss_hint,
            reset_hints,
            first_project_notice,
            dismiss_first_project_notice,
            accounts,
            projects,
            create_project,
            rename_project,
            set_project_account,
            delete_project,
            repos,
            repo_picker,
            add_repo,
            move_repo,
            repos_folders,
            set_repos_folders,
            clone_proposals,
            link_clone,
            add_local_repo,
            untrack_repo,
            pending_setups,
            set_up_repo,
            skip_repo_setup,
            repo_accounts,
            auto_review_cost,
            clear_cache,
            inbox,
            poll_inbox,
            select_project,
            set_poll_minutes,
            large_diff_lines,
            set_large_diff_lines,
            pr_diff,
            pr_file,
            queue_review,
            models,
            review_model,
            set_review_model,
            run,
            run_progress,
            run_prompt,
            review_state,
            cancel_run,
            stop_run,
            run_timeout_minutes,
            set_run_timeout_minutes,
            set_repo_auto_review,
            subscription_guard,
            set_subscription_guard,
            check_updates,
            set_check_updates,
            update_notice,
            install_update,
            quit,
            review,
            runs,
            review_at,
            run_diff,
            visit,
            delete_review,
            post_draft,
            save_post_draft,
            post_review,
            delete_pending_review,
            review_markdown,
            comment_draft,
            save_comment_draft,
            post_comment,
            remove_posted_badge,
            issue_draft,
            save_issue_draft,
            create_issue,
            issue_lane,
            resolved_on_github,
            ignore_finding,
            reopen_finding,
            edit_finding,
            add_finding,
            failing_checks,
            open_on_github,
            open_url,
            open_licences,
            linked_issues,
            issue_peek,
            issues,
            triage,
            triage_command,
            lanes,
            set_lanes,
            triage_target,
            set_triage_target,
            after_create_issue,
            set_after_create_issue,
            project_issue_peek,
            pr_stack,
            viewed_files,
            set_viewed,
            editor_command,
            set_editor_command,
            open_in_editor,
            prompt,
            default_prompt,
            save_prompt,
            reset_prompt,
            dismiss_default_changed,
            preview_prompt,
            chat_default,
            set_chat_default,
            threads,
            ask,
            messages,
            proposals,
            apply_proposal,
            discard_proposal,
            set_thread_model,
            send_message,
            stop_turn,
            delete_thread,
            thread_terminal_command,
            leave_pr
        ])
        // Closing while a Run is in progress asks first; the page calls `quit` on yes.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Arc<App>>().busy()
            {
                api.prevent_close();
                let _ = window.emit("confirm-quit", ());
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build the window")
        .run(|handle, event| {
            // Closing the only window exits the app; take every child group down with it.
            if let RunEvent::Exit = event
                && let Some(app) = handle.try_state::<Arc<App>>()
            {
                app.shutdown();
            }
        });
}
