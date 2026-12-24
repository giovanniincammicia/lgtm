//! Says that Reviews ended: in the page while the window is focused, through the OS otherwise.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

use lgtm_core::{EndedAs, ReviewEnd};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_notification::NotificationExt;

/// Reviews that end this close together (a queue failing for one reason) are announced as one.
const QUIET: Duration = Duration::from_secs(3);
const LISTED: usize = 4;

pub fn watch<R: Runtime>(handle: &AppHandle<R>, ends: &Receiver<ReviewEnd>) {
    while let Some(batch) = next_batch(ends, QUIET) {
        let focused = handle.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(true));
        announce(
            &batch,
            focused,
            |ends| drop(handle.emit("reviews-ended", ends)),
            |title, body| drop(handle.notification().builder().title(title).body(body).show()),
        );
    }
}

fn next_batch(ends: &Receiver<ReviewEnd>, quiet: Duration) -> Option<Vec<ReviewEnd>> {
    let mut batch = vec![ends.recv().ok()?];
    loop {
        match ends.recv_timeout(quiet) {
            Ok(end) => batch.push(end),
            Err(RecvTimeoutError::Timeout) => return Some(batch),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn announce(ends: &[ReviewEnd], focused: bool, page: impl FnOnce(&[ReviewEnd]), os: impl FnOnce(String, String)) {
    if focused {
        return page(ends);
    }
    let name = |e: &ReviewEnd| format!("{} #{}", e.pr.repository.name_with_owner, e.pr.number);
    let (title, body) = match ends {
        [one] => (format!("Review {}: {}", word(one.outcome), name(one)), one.pr.title.clone()),
        _ => {
            let mut lines: Vec<_> = ends.iter().take(LISTED).map(|e| format!("{}: {}", name(e), word(e.outcome))).collect();
            if ends.len() > LISTED {
                lines.push(format!("and {} more", ends.len() - LISTED));
            }
            (format!("{} Reviews ended", ends.len()), lines.join("\n"))
        }
    };
    os(title, plain(body));
}

fn word(outcome: EndedAs) -> &'static str {
    match outcome {
        EndedAs::Done => "done",
        EndedAs::Incomplete => "incomplete",
        EndedAs::Failed => "failed",
    }
}

/// Linux notification servers read the body as markup, and a PR title is anyone's text.
fn plain(body: String) -> String {
    if cfg!(target_os = "linux") {
        return body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::RefCell, sync::mpsc::channel};

    fn end(n: u64, title: &str, outcome: EndedAs) -> ReviewEnd {
        let pr = serde_json::from_value(json!({
            "id": format!("PR_{n}"), "number": n, "title": title, "url": format!("https://github.com/acme/web/pull/{n}"),
            "isDraft": false, "updatedAt": "2026-10-18T08:00:00Z", "viewerDidAuthor": false,
            "repository": { "nameWithOwner": "acme/web" }, "author": { "login": "carol" },
            "headRefOid": "abc", "baseRefName": "main", "headRefName": "b", "isCrossRepository": false,
            "additions": 1, "deletions": 0, "changedFiles": 1, "mergeable": "MERGEABLE", "reviewDecision": null,
            "statusCheckRollup": null, "reviewRequests": { "nodes": [] }, "viewerLatestReview": null,
            "closingIssuesReferences": { "nodes": [] }, "stack": null, "stackEntry": null, "baseRef": null
        }));
        ReviewEnd { pr: pr.unwrap(), outcome }
    }

    fn announced(ends: &[ReviewEnd], focused: bool) -> (usize, Option<(String, String)>) {
        let (page, os) = (RefCell::new(0), RefCell::new(None));
        announce(ends, focused, |e| *page.borrow_mut() = e.len(), |t, b| *os.borrow_mut() = Some((t, b)));
        (page.into_inner(), os.into_inner())
    }

    #[test]
    fn a_focused_window_gets_only_the_toast() {
        assert_eq!(announced(&[end(7, "Fix login", EndedAs::Done)], true), (1, None));
    }

    #[test]
    fn an_unfocused_window_gets_only_the_os_notification() {
        let (page, os) = announced(&[end(7, "Fix login", EndedAs::Failed)], false);
        assert_eq!((page, os), (0, Some(("Review failed: acme/web #7".into(), "Fix login".into()))));
    }

    #[test]
    fn several_reviews_make_one_os_notification() {
        let ends: Vec<_> = (1..=6).map(|n| end(n, "x", EndedAs::Incomplete)).collect();
        let (_, os) = announced(&ends, false);
        let (title, body) = os.unwrap();
        assert_eq!(title, "6 Reviews ended");
        assert_eq!(
            body,
            "acme/web #1: incomplete\nacme/web #2: incomplete\nacme/web #3: incomplete\nacme/web #4: incomplete\nand 2 more"
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_pr_title_cannot_add_markup() {
        let (_, os) = announced(&[end(7, "<img src=x> & co", EndedAs::Done)], false);
        assert_eq!(os.unwrap().1, "&lt;img src=x&gt; &amp; co");
    }

    #[test]
    fn reviews_ending_close_together_are_one_batch_and_a_later_one_its_own() {
        let (tx, rx) = channel();
        tx.send(end(1, "x", EndedAs::Done)).unwrap();
        tx.send(end(2, "x", EndedAs::Done)).unwrap();
        let quiet = Duration::from_millis(50);
        assert_eq!(next_batch(&rx, quiet).unwrap().len(), 2);
        tx.send(end(3, "x", EndedAs::Done)).unwrap();
        assert_eq!(next_batch(&rx, quiet).unwrap().len(), 1);
        drop(tx);
        assert_eq!(next_batch(&rx, quiet), None);
    }
}
