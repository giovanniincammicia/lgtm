//! The app's private MCP servers, over stdio as the CLI sees them. The CLI spawns a tiny
//! relay (`relay`) that connects to a local socket the app listens on for one Run or
//! Thread, so tool calls land in the app's own state: a Unix socket on Linux and macOS, a
//! named pipe on Windows. Newline-delimited JSON-RPC.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub use interprocess::local_socket::{Listener, Stream};
use interprocess::local_socket::{GenericFilePath, ListenerOptions, ToFsName, traits::Stream as _};
use serde_json::{Value, json};

/// Listens for one of the app's MCP servers as `name`. Returns the listener and the address
/// the relay connects to. Only this user can connect.
pub fn listen(data_dir: &Path, name: &str) -> Result<(Listener, PathBuf), String> {
    let path = address(data_dir, name)?;
    let fs_name = path.as_path().to_fs_name::<GenericFilePath>().map_err(|e| format!("socket {}: {e}", path.display()))?;
    // The app removes the socket itself: a dropped server must not unlink its replacement's.
    let options = ListenerOptions::new().name(fs_name).reclaim_name(false);
    #[cfg(windows)]
    let options = {
        use interprocess::os::windows::{local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor};
        // Full access for the pipe's owner (this user), none for anyone else; the default
        // would let every user read.
        let sd = SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)"))
            .map_err(|e| format!("pipe security: {e}"))?;
        options.security_descriptor(sd)
    };
    let listener = options.create_sync().map_err(|e| format!("listen on {}: {e}", path.display()))?;
    Ok((listener, path))
}

/// `<data>/sockets/<name>.sock`, in a folder only the user can open. Kept short: macOS caps a
/// socket path at 104 bytes.
#[cfg(unix)]
fn address(data_dir: &Path, name: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = data_dir.join("sockets");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("lock {}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.sock"));
    let _ = std::fs::remove_file(&path);
    Ok(path)
}

/// A pipe name of its own per listener: a dropped server's pipe can linger while its
/// replacement starts, and two pipe servers cannot share a name.
#[cfg(windows)]
fn address(_data_dir: &Path, name: &str) -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    Ok(PathBuf::from(format!(r"\\.\pipe\lgtm-{}-{n}-{name}", std::process::id())))
}

/// Connects to the app's socket at `path`.
pub fn connect(path: &Path) -> std::io::Result<Stream> {
    Stream::connect(path.to_fs_name::<GenericFilePath>()?)
}

/// Ends a connection the app accepted, from the app's side: a read blocked on it returns,
/// and the relay sees the end.
pub fn hang_up(stream: &Stream) {
    #[cfg(unix)]
    {
        let Stream::UdSocket(s) = stream;
        let _ = s.inner().shutdown(std::net::Shutdown::Both);
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsHandle, AsRawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn DisconnectNamedPipe(pipe: *mut std::ffi::c_void) -> i32;
        }
        let Stream::NamedPipe(s) = stream;
        // SAFETY: a live server end of a named pipe, borrowed for the call.
        unsafe { DisconnectNamedPipe(s.as_handle().as_raw_handle()) };
    }
}

/// Removes what `listen` left behind: the socket file (a pipe goes with its listener).
pub fn unlisten(path: &Path) {
    if cfg!(unix) {
        let _ = std::fs::remove_file(path);
    }
}

/// One tool: its name, the description and input schema the agent sees, all fixed in code.
pub struct Tool<C> {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    /// Ok: the reply text. Err: an error the agent can act on (sent as a tool error, never a
    /// protocol error, which the CLI would hide from the model).
    pub call: fn(&rusqlite::Connection, &C, &Value) -> Result<String, String>,
}

/// Serves one client connection until it closes. `call` runs each `tools/call` by name.
pub fn serve<C>(stream: Stream, server: &str, tools: &[Tool<C>], mut call: impl FnMut(&Tool<C>, &Value) -> Result<String, String>) {
    let mut out = &stream;
    for line in BufReader::new(&stream).lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        // Notifications (no id) need no answer.
        let Some(id) = msg.get("id").cloned() else { continue };
        let params = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or_default() {
            "initialize" => Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-11-25"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": server, "version": "1" }
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools.iter().map(|t| json!({
                "name": t.name, "description": t.description, "inputSchema": (t.schema)()
            })).collect::<Vec<_>>() })),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                let args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
                let reply = match tools.iter().find(|t| t.name == name) {
                    Some(tool) => call(tool, &args),
                    None => Err(format!("there is no tool {name:?}")),
                };
                let (text, is_error) = match reply {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                };
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
            }
            // Includes the newer `server/discover`: the CLI falls back to `initialize`.
            other => Err(json!({ "code": -32601, "message": format!("method not found: {other}") })),
        };
        let reply = match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

/// The relay the CLI runs as its stdio MCP server: copies stdin to the socket at `path` and
/// the socket to stdout, until either side closes.
pub fn relay(path: &str) -> std::io::Result<()> {
    let sock = Arc::new(connect(Path::new(path))?);
    let to_app = sock.clone();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut &*to_app);
        // The CLI is done with us. Exiting closes the socket, so the app sees the end (a
        // named pipe has no half-close to tell it otherwise).
        std::process::exit(0);
    });
    // Not io::copy: it may hold a reply in stdout's buffer.
    let (mut stdout, mut buf) = (std::io::stdout().lock(), [0u8; 8192]);
    loop {
        match std::io::Read::read(&mut &*sock, &mut buf)? {
            0 => return Ok(()),
            n => {
                stdout.write_all(&buf[..n])?;
                stdout.flush()?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use interprocess::{TryClone, local_socket::traits::Listener as _};

    /// macOS caps a socket path at 104 bytes (Linux at 108); the CI runner's home stands in
    /// for a typical one.
    #[cfg(unix)]
    #[test]
    fn a_socket_in_the_default_data_folder_fits_the_macos_limit() {
        let path = dirs::data_local_dir().unwrap().join("lgtm/sockets/thread-9999999.sock");
        assert!(path.as_os_str().len() < 104, "{} is too long", path.display());
    }

    #[test]
    fn hanging_up_wakes_the_server_s_read_and_ends_the_relay_s_side() {
        let dir = tempfile::tempdir().unwrap();
        let (listener, path) = super::listen(dir.path(), "t").unwrap();
        let mut relay = super::connect(&path).unwrap();
        let server = listener.accept().unwrap();
        let handle = server.try_clone().unwrap();
        // Reads until the connection ends; the relay stays open, so only a hang-up ends it.
        let reader = std::thread::spawn(move || {
            let (mut total, mut buf) = (0, [0u8; 8]);
            while let Ok(n @ 1..) = (&server).read(&mut buf) {
                total += n;
            }
            total
        });
        relay.write_all(b"hi").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        super::hang_up(&handle);
        assert_eq!(reader.join().unwrap(), 2);
        assert_eq!(relay.read(&mut [0u8; 8]).unwrap_or(0), 0, "the relay sees the end");
        super::unlisten(&path);
    }
}
