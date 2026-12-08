//! cURL command import/export. IMPLEMENTED BY WORKER — signatures are fixed.
use crate::model::Request;

/// Parse a `curl ...` command line (as copied from browser devtools) into a Request.
pub fn parse_curl(_cmd: &str) -> Result<Request, String> {
    todo!()
}

/// Render a Request as a single-line-per-flag bash cURL command.
pub fn to_curl(_req: &Request) -> String {
    todo!()
}
