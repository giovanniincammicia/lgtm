#![cfg(unix)]

use std::path::Path;

use lgtm_core::login_shell_path;

#[test]
fn reads_path_from_a_login_interactive_shell_ignoring_rc_noise() {
    // The fake appends its flags to PATH so the test sees how the shell was asked.
    let shell = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fakes/login-shell");
    assert_eq!(login_shell_path(&shell).unwrap(), "/home/me/.local/bin:/usr/bin:-ilc");
}

#[test]
fn a_broken_shell_says_why() {
    assert_eq!(login_shell_path(Path::new("false")).unwrap_err(), "exited with exit status: 1");
    assert!(login_shell_path(Path::new("/nonexistent/shell")).unwrap_err().starts_with("could not start:"));
}
