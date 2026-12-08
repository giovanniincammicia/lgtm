mod support;

use support::{Harness, wait_for};

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS opens through /usr/bin/open by full path: no fake can stand in")]
fn the_licences_link_opens_the_bundled_notice_and_licence_files() {
    let h = Harness::new();
    h.install_opener();
    let dir = h.path("resources");
    std::fs::create_dir_all(&dir).unwrap();
    let app = h.app();

    // A build without the files says which one is missing and opens nothing.
    let err = app.open_licences(&dir).unwrap_err();
    assert!(err.contains("LICENSE"), "{err}");
    assert!(h.calls("opener").is_empty());

    // `.txt`, so every OS has a viewer for them.
    for f in ["LICENSE.txt", "NOTICE.txt", "THIRD-PARTY-LICENSES.txt"] {
        std::fs::write(dir.join(f), "text").unwrap();
    }
    app.open_licences(&dir).unwrap();

    let mut opened = wait_for(|| Some(h.calls("opener")).filter(|c| c.len() == 3));
    opened.sort();
    let at = |f: &str| dir.join(f).to_string_lossy().into_owned();
    assert_eq!(opened, [at("LICENSE.txt"), at("NOTICE.txt"), at("THIRD-PARTY-LICENSES.txt")]);
}
