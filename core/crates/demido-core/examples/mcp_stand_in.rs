//! A made-up MCP server at an address, with its sign-in service, to try Tools by hand without a real one:
//!
//!     cargo run -p demido-core --example mcp_stand_in -- 7440
//!     DEMIDO_DEV_MCP=127.0.0.1:7440 demido serve        # a debug build
//!
//! Add `http://127.0.0.1:7440/mcp` in Tools. What goes wrong is switched on while it runs, by the names in `Ways`:
//!
//!     curl -d '{"sign_in": true, "changed": true}' http://127.0.0.1:7440/ways

#[allow(dead_code, reason = "the tests use more of it")]
#[path = "../src/packages/stand_in.rs"]
mod stand_in;

#[tokio::main]
async fn main() {
    let port = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(7440);
    let stand = stand_in::StandIn::start(port).await;
    println!("{}", stand.mcp());
    std::future::pending::<()>().await;
}
