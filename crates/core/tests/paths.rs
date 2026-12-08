//! Its own test binary: it sets process-wide env vars, which would race other tests.

#[cfg(target_os = "linux")]
#[test]
fn linux_keeps_its_home_paths_even_when_xdg_vars_point_elsewhere() {
    // SAFETY: the only test in this binary, so no other thread reads the env.
    unsafe {
        std::env::set_var("HOME", "/home/me");
        std::env::remove_var("LGTM_DATA_HOME");
        // Set to elsewhere: the app must keep its $HOME paths so existing data never moves.
        for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"] {
            std::env::set_var(var, "/elsewhere");
        }
    }
    assert_eq!(lgtm_core::data_dir(), std::path::Path::new("/home/me/.local/share/lgtm"));
    assert_eq!(lgtm_core::log_dir(), std::path::Path::new("/home/me/.local/state/lgtm/logs"));
    assert_eq!(lgtm_core::cache_dir(), std::path::Path::new("/home/me/.cache/lgtm"));
    assert_eq!(lgtm_core::config_dir(), std::path::Path::new("/home/me/.config/lgtm"));
    assert_eq!(lgtm_core::home_dir(), std::path::Path::new("/home/me"));

    unsafe { std::env::set_var("LGTM_DATA_HOME", "/tmp/lgtm-data") };
    assert_eq!(lgtm_core::data_dir(), std::path::Path::new("/tmp/lgtm-data"));
}
