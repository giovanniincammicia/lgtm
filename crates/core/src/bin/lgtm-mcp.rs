//! The stdio MCP relay `claude` spawns in tests (the app binary does the same with
//! `--mcp-relay <socket>`).

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: lgtm-mcp <socket>");
        std::process::exit(2);
    };
    if let Err(e) = lgtm_core::mcp_relay(&path) {
        eprintln!("lgtm-mcp: {e}");
        std::process::exit(1);
    }
}
