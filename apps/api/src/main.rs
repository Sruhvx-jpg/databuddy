#![forbid(unsafe_code)]

use db_http::{ApiResponse, ErrorCode};
use db_mcp::ALLOWED_MCP_TOOLS;

fn main() {
    let boot = ApiResponse::ok("databuddy-api-bootstrap");
    debug_assert_eq!(boot.status, 200);
    debug_assert_eq!(ErrorCode::InsufficientCredits.http_status(), 402);
    debug_assert_eq!(ALLOWED_MCP_TOOLS.len(), 7);
}
