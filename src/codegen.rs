//! Code snippet generation. IMPLEMENTED BY WORKER — signatures are fixed.
use crate::model::Request;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Curl,
    HttpRaw,
    PythonRequests,
    JavaScriptFetch,
    NodeAxios,
    RustReqwest,
    GoNetHttp,
    Httpie,
}

impl Language {
    pub const ALL: [Language; 8] = [
        Language::Curl,
        Language::HttpRaw,
        Language::PythonRequests,
        Language::JavaScriptFetch,
        Language::NodeAxios,
        Language::RustReqwest,
        Language::GoNetHttp,
        Language::Httpie,
    ];
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Language::Curl => "cURL",
            Language::HttpRaw => "HTTP",
            Language::PythonRequests => "Python – requests",
            Language::JavaScriptFetch => "JavaScript – fetch",
            Language::NodeAxios => "Node.js – axios",
            Language::RustReqwest => "Rust – reqwest",
            Language::GoNetHttp => "Go – net/http",
            Language::Httpie => "HTTPie",
        })
    }
}

/// Generate a snippet for an already-resolved request.
pub fn generate(_req: &Request, _lang: Language) -> String {
    todo!()
}
