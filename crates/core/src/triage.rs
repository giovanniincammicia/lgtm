//! The Issues view: a Project's open Issues placed in Lanes. A Lane is one GitHub label; the
//! first Lane, Triage, has no label and takes every open Issue no other Lane claims.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::inbox::{Label, Nodes, RepoRef};

/// The title of the fixed first Lane.
pub const TRIAGE: &str = "Triage";

/// The labelled Lanes when nothing is set.
pub fn default_lanes() -> Vec<String> {
    vec!["bug".into(), "enhancement".into()]
}

/// `lanes` trimmed; refused when a label is blank or repeated (ignoring case).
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

/// An open Issue as the Issues view lists it.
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

/// One Lane of the board: Triage (no label) or a labelled one titled by its label.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueLane {
    pub title: String,
    pub label: Option<String>,
    pub issues: Vec<TriageIssue>,
}

/// A repo of the Project, with what triage needs to know about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TriageRepo {
    /// owner/name
    pub name: String,
    /// The user's own clone, where a triage session runs. None: "Link a clone first".
    pub clone: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssuesView {
    pub repos: Vec<TriageRepo>,
    /// Triage first, then the labelled Lanes in order, empty ones included; Issues in GitHub's
    /// order (recently updated first).
    pub lanes: Vec<IssueLane>,
}

/// The board index of the Lane an Issue labelled `labels` sits in: the leftmost of `lanes` it
/// carries, plus one; 0 (Triage) when it carries none.
pub fn lane_of(labels: &[Label], lanes: &[String]) -> usize {
    lanes.iter().position(|l| labels.iter().any(|x| x.name.eq_ignore_ascii_case(l))).map_or(0, |i| i + 1)
}

/// The title of board Lane `index` for `lanes`.
pub fn title(lanes: &[String], index: usize) -> String {
    if index == 0 { TRIAGE.into() } else { lanes[index - 1].clone() }
}

/// `issues` placed in Triage and `lanes`.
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
