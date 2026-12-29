use lgtm_core::save_run_log;
use std::fs;

#[test]
fn a_saved_log_is_named_after_its_repo_pr_and_run_and_never_replaces_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = save_run_log(dir.path(), "acme/api", 7, 42, "one").unwrap();
    let second = save_run_log(dir.path(), "acme/api", 7, 42, "two").unwrap();
    assert_eq!(first, dir.path().join("review-acme-api-7-42.txt"));
    assert_eq!(second, dir.path().join("review-acme-api-7-42 (1).txt"));
    assert_eq!(fs::read_to_string(first).unwrap(), "one");
    assert_eq!(fs::read_to_string(second).unwrap(), "two");
}

#[test]
fn a_repo_name_cannot_lead_the_log_out_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = save_run_log(dir.path(), r"../..\a:b*c", 7, 42, "x").unwrap();
    assert_eq!(path, dir.path().join("review-..-..-a-b-c-7-42.txt"));
}

#[test]
fn a_log_that_cannot_be_saved_says_where_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let error = save_run_log(&dir.path().join("missing"), "acme/api", 7, 42, "x").unwrap_err();
    assert!(error.contains("missing") && error.contains("review-acme-api-7-42.txt"), "{error}");
}
