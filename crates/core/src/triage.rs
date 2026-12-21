use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::inbox::{Label, Nodes, RepoRef};

pub const TRIAGE: &str = "Triage";

pub fn default_lanes() -> Vec<String> {
    vec!["bug".into(), "enhancement".into()]
}

/// The roles of docs/agents/triage-labels.md, in board order.
const TRIAGE_ROLES: [&str; 5] = ["needs-triage", "needs-info", "ready-for-agent", "ready-for-human", "wontfix"];

/// The triage labels among `known` (spelled as the repo has them); the defaults when it has none.
pub fn lanes_from_labels(known: &[String]) -> Vec<String> {
    let found: Vec<String> = TRIAGE_ROLES
        .iter()
        .filter_map(|r| known.iter().find(|k| k.eq_ignore_ascii_case(r)).cloned())
        .collect();
    if found.is_empty() { default_lanes() } else { found }
}

pub fn validate(lanes: Vec<String>) -> Result<Vec<String>, String> {
    let lanes: Vec<String> = lanes.iter().map(|l| l.trim().to_owned()).collect();
    for (i, l) in lanes.iter().enumerate() {
        if l.is_empty() {
            return Err("A Lane needs a label.".into());
        }
        if lanes[..i].iter().any(|o| o.eq_ignore_ascii_case(l)) {
            return Err(format!("\"{l}\" is already a Lane."));
        }
    }
    Ok(lanes)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriageIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub updated_at: String,
    pub repository: RepoRef,
    pub labels: Nodes<Label>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueLane {
    pub title: String,
    pub label: Option<String>,
    pub issues: Vec<TriageIssue>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TriageRepo {
    pub name: String,
    pub clone: Option<PathBuf>,
    /// The repo's own labels as of the last Inbox poll; None before the first one.
    pub labels: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssuesView {
    pub repos: Vec<TriageRepo>,
    /// Issues keep GitHub's order (recently updated first).
    pub lanes: Vec<IssueLane>,
}

pub fn lane_of(labels: &[Label], lanes: &[String]) -> usize {
    lanes.iter().position(|l| labels.iter().any(|x| x.name.eq_ignore_ascii_case(l))).map_or(0, |i| i + 1)
}

pub fn title(lanes: &[String], index: usize) -> String {
    if index == 0 { TRIAGE.into() } else { lanes[index - 1].clone() }
}

pub fn group(issues: Vec<TriageIssue>, lanes: &[String]) -> Vec<IssueLane> {
    let mut board: Vec<IssueLane> = std::iter::once(None)
        .chain(lanes.iter().map(Some))
        .enumerate()
        .map(|(i, label)| IssueLane { title: title(lanes, i), label: label.cloned(), issues: vec![] })
        .collect();
    for issue in issues {
        board[lane_of(&issue.labels.nodes, lanes)].issues.push(issue);
    }
    board
}
