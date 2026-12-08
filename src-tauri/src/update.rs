//! The update check: at launch the Inbox asks whether the release's `latest.json` names a newer
//! version. It never installs on its own; the user picks Update or Later.

use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::UpdaterExt;

/// Where `.deb` and `.rpm` installs are sent, since the updater can't replace a package install.
const RELEASE_PAGE: &str = "https://github.com/giovanniincammicia/lgtm/releases/latest";

/// A newer release. `release_page` is set when this install updates through its package
/// manager instead (`.deb`, `.rpm`): the notice links there rather than offering Update.
#[derive(Debug, Serialize, PartialEq)]
pub struct UpdateNotice {
    pub version: String,
    pub release_page: Option<String>,
}

/// True when this install came from a `.deb` or `.rpm`.
pub fn package_install() -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    matches!(bundle_type(), Some(BundleType::Deb | BundleType::Rpm))
}

/// The newer release, if any. With `on` false (the "Check for updates" setting) it makes no request.
pub async fn notice<R: Runtime>(app: &AppHandle<R>, on: bool, package_install: bool) -> Result<Option<UpdateNotice>, String> {
    if !on {
        return Ok(None);
    }
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| UpdateNotice { version: u.version, release_page: package_install.then(|| RELEASE_PAGE.into()) }))
}

/// Downloads, verifies and installs the newer release, then restarts into it.
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let Some(update) = update else { return Err("no newer version to install".into()) };
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    /// Serves `body` as every response on a local port; returns the `latest.json` URL and the request count.
    fn serve(body: String) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (url, hits)
    }

    /// A mock app at version 0.1.0 whose updater reads `endpoint`.
    fn app(endpoint: &str) -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().version = Some("0.1.0".into());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), serde_json::json!({ "pubkey": "test", "endpoints": [endpoint] }));
        tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap()
    }

    /// The fixture `latest.json` with its version set to `version`.
    fn latest(version: &str) -> String {
        let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/latest.json")).unwrap();
        fixture.replace("\"0.2.0\"", &format!("\"{version}\""))
    }

    #[test]
    fn a_newer_latest_json_shows_the_notice() {
        let (url, _) = serve(latest("0.2.0"));
        let app = app(&url);
        let got = tauri::async_runtime::block_on(notice(app.handle(), true, false)).unwrap();
        assert_eq!(got, Some(UpdateNotice { version: "0.2.0".into(), release_page: None }));
    }

    #[test]
    fn the_same_version_shows_nothing() {
        let (url, _) = serve(latest("0.1.0"));
        let app = app(&url);
        assert_eq!(tauri::async_runtime::block_on(notice(app.handle(), true, false)).unwrap(), None);
    }

    #[test]
    fn a_package_install_links_to_the_release_page() {
        let (url, _) = serve(latest("0.2.0"));
        let app = app(&url);
        let got = tauri::async_runtime::block_on(notice(app.handle(), true, true)).unwrap().unwrap();
        assert_eq!(got.release_page.as_deref(), Some("https://github.com/giovanniincammicia/lgtm/releases/latest"));
    }

    #[test]
    fn checking_off_makes_no_request() {
        let (url, hits) = serve(latest("0.2.0"));
        let app = app(&url);
        assert_eq!(tauri::async_runtime::block_on(notice(app.handle(), false, false)).unwrap(), None);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}
