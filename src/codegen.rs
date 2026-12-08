//! Code snippet generation. IMPLEMENTED BY WORKER — signatures are fixed.
use crate::curl::{enabled_pairs, encode_pairs, sh_quote};
use crate::http;
use crate::model::{Body, Method, Request};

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

/// Fixed multipart boundary used by the raw HTTP renderer.
const BOUNDARY: &str = "RapidPostBoundary7MA4YWxkTrZu0gW";

/// Generate a snippet for an already-resolved request.
pub fn generate(req: &Request, lang: Language) -> String {
    match lang {
        Language::Curl => crate::curl::to_curl(req),
        Language::HttpRaw => http_raw(req),
        Language::PythonRequests => python(req),
        Language::JavaScriptFetch => javascript_fetch(req),
        Language::NodeAxios => node_axios(req),
        Language::RustReqwest => rust_reqwest(req),
        Language::GoNetHttp => go_net_http(req),
        Language::Httpie => httpie(req),
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// URL to show in snippets; falls back to the raw text when it cannot be built.
fn url_of(req: &Request) -> (String, Option<url::Url>) {
    match http::build_url(req) {
        Ok(u) => (u.to_string(), Some(u)),
        Err(_) => (req.url.clone(), None),
    }
}

/// Double-quoted string literal that is valid in Python, JavaScript and Go.
fn dq(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// Rust string literal (Debug escapes are valid Rust, including control characters).
fn rs(s: &str) -> String {
    format!("{s:?}")
}

fn method_lower(req: &Request) -> String {
    req.method.as_str().to_ascii_lowercase()
}

/// Escapes a multipart field name for a quoted `name="..."` parameter, like browsers do.
fn escape_field_name(name: &str) -> String {
    name.replace('\r', "%0D").replace('\n', "%0A").replace('"', "%22")
}

/// Serialized body for the raw HTTP renderer (multipart uses the fixed boundary).
fn encoded_body(req: &Request) -> Option<String> {
    match &req.body {
        Body::None => None,
        Body::Raw { text, .. } => Some(text.clone()),
        Body::UrlEncoded(kvs) => Some(encode_pairs(&enabled_pairs(kvs))),
        Body::FormData(kvs) => {
            let mut out = String::new();
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{v}\r\n",
                    escape_field_name(k)
                ));
            }
            out.push_str(&format!("--{BOUNDARY}--\r\n"));
            Some(out)
        }
    }
}

// ---------------------------------------------------------------------------
// Raw HTTP/1.1 message
// ---------------------------------------------------------------------------

fn http_raw(req: &Request) -> String {
    let mut headers = http::effective_headers(req);
    let has = |hs: &[(String, String)], name: &str| hs.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));

    let (target, host) = match http::build_url(req) {
        Ok(u) => {
            let mut target = u.path().to_string();
            if let Some(q) = u.query() {
                target.push('?');
                target.push_str(q);
            }
            let mut host = u.host_str().unwrap_or("").to_string();
            if let Some(port) = u.port() {
                host.push_str(&format!(":{port}"));
            }
            (target, Some(host))
        }
        Err(_) => (req.url.clone(), None),
    };

    let body = encoded_body(req);
    if let Some(b) = &body {
        if matches!(req.body, Body::FormData(_)) && !has(&headers, "content-type") {
            headers.push((
                "Content-Type".into(),
                format!("multipart/form-data; boundary={BOUNDARY}"),
            ));
        }
        if !has(&headers, "content-length") {
            headers.push(("Content-Length".into(), b.len().to_string()));
        }
    }

    let mut lines = vec![format!("{} {} HTTP/1.1", req.method.as_str(), target)];
    if let Some(host) = host {
        if !has(&headers, "host") {
            lines.push(format!("Host: {host}"));
        }
    }
    lines.extend(headers.into_iter().map(|(k, v)| format!("{k}: {v}")));
    let mut out = lines.join("\r\n");
    out.push_str("\r\n\r\n");
    if let Some(b) = body {
        out.push_str(&b);
    }
    out
}

// ---------------------------------------------------------------------------
// Python
// ---------------------------------------------------------------------------

fn python(req: &Request) -> String {
    let (url, _) = url_of(req);
    let mut out = String::from("import requests\n\n");
    out.push_str(&format!("url = {}\n", dq(&url)));
    let headers = http::effective_headers(req);
    if headers.is_empty() {
        out.push_str("headers = {}\n");
    } else {
        out.push_str("headers = {\n");
        for (k, v) in &headers {
            out.push_str(&format!("    {}: {},\n", dq(k), dq(v)));
        }
        out.push_str("}\n");
    }

    let mut args = vec!["headers=headers".to_string()];
    match &req.body {
        Body::None => {}
        Body::Raw { text, .. } => {
            out.push_str(&format!("payload = {}\n", dq(text)));
            args.push("data=payload".into());
        }
        Body::UrlEncoded(kvs) => {
            // A list of tuples keeps repeated keys, which a dict literal would collapse.
            out.push_str("data = [\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("    ({}, {}),\n", dq(k), dq(v)));
            }
            out.push_str("]\n");
            args.push("data=data".into());
        }
        Body::FormData(kvs) => {
            out.push_str("files = [\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("    ({}, (None, {})),\n", dq(k), dq(v)));
            }
            out.push_str("]\n");
            args.push("files=files".into());
        }
    }
    out.push_str(&format!(
        "\nresponse = requests.request({}, url, {})\nprint(response.text)\n",
        dq(req.method.as_str()),
        args.join(", ")
    ));
    out
}

// ---------------------------------------------------------------------------
// JavaScript fetch / Node axios
// ---------------------------------------------------------------------------

fn js_headers_object(headers: &[(String, String)], prefix: &[&str]) -> String {
    let mut out = String::from("const headers = {\n");
    for p in prefix {
        out.push_str(&format!("  {p},\n"));
    }
    for (k, v) in headers {
        out.push_str(&format!("  {}: {},\n", dq(k), dq(v)));
    }
    out.push_str("};\n");
    out
}

/// Body that can be sent for the request method (GET and HEAD cannot carry one).
fn body_for_method(req: &Request) -> &Body {
    match req.method {
        Method::Get | Method::Head => &Body::None,
        _ => &req.body,
    }
}

fn javascript_fetch(req: &Request) -> String {
    let (url, _) = url_of(req);
    let mut out = format!("const url = {};\n\n", dq(&url));
    let mut body_expr: Option<&str> = None;
    let body = body_for_method(req);
    if !matches!(req.body, Body::None) && matches!(body, Body::None) {
        out.push_str("// fetch rejects a body on GET and HEAD requests, so the body is omitted.\n\n");
    }
    match body {
        Body::None => {}
        Body::Raw { text, .. } => {
            out.push_str(&format!("const body = {};\n\n", dq(text)));
            body_expr = Some("body");
        }
        Body::UrlEncoded(kvs) => {
            out.push_str("const params = new URLSearchParams([\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("  [{}, {}],\n", dq(k), dq(v)));
            }
            out.push_str("]);\n\n");
            body_expr = Some("params");
        }
        Body::FormData(kvs) => {
            out.push_str("const form = new FormData();\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("form.append({}, {});\n", dq(k), dq(v)));
            }
            out.push('\n');
            body_expr = Some("form");
        }
    }
    out.push_str(&js_headers_object(&http::effective_headers(req), &[]));
    out.push_str(&format!(
        "\nconst options = {{\n  method: {},\n  headers,\n",
        dq(req.method.as_str())
    ));
    if let Some(b) = body_expr {
        out.push_str(&format!("  body: {b},\n"));
    }
    out.push_str("};\n\n");
    out.push_str(
        "fetch(url, options)\n  .then((response) => response.text())\n  .then((text) => console.log(text))\n  .catch((error) => console.error(error));\n",
    );
    out
}

fn node_axios(req: &Request) -> String {
    let (url, _) = url_of(req);
    let mut out = String::from("const axios = require(\"axios\");\n\n");
    let mut prefix: Vec<&str> = Vec::new();
    let mut data_expr: Option<&str> = None;
    match &req.body {
        Body::None => {}
        Body::Raw { text, .. } => {
            out.push_str(&format!("const data = {};\n\n", dq(text)));
            data_expr = Some("data");
        }
        Body::UrlEncoded(kvs) => {
            out.push_str("const data = new URLSearchParams([\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("  [{}, {}],\n", dq(k), dq(v)));
            }
            out.push_str("]).toString();\n\n");
            data_expr = Some("data");
        }
        Body::FormData(kvs) => {
            // The form-data package builds its own multipart headers; they must be merged in.
            out = String::from(
                "const axios = require(\"axios\");\nconst FormData = require(\"form-data\");\n\n",
            );
            out.push_str("const data = new FormData();\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("data.append({}, {});\n", dq(k), dq(v)));
            }
            out.push('\n');
            prefix.push("...data.getHeaders()");
            data_expr = Some("data");
        }
    }
    out.push_str(&js_headers_object(&http::effective_headers(req), &prefix));
    out.push_str(&format!(
        "\nconst config = {{\n  method: {},\n  url: {},\n  headers,\n",
        dq(&method_lower(req)),
        dq(&url)
    ));
    if let Some(d) = data_expr {
        out.push_str(&format!("  data: {d},\n"));
    }
    out.push_str("};\n\n");
    out.push_str(
        "axios(config)\n  .then((response) => console.log(response.data))\n  .catch((error) => console.error(error));\n",
    );
    out
}

// ---------------------------------------------------------------------------
// Rust reqwest
// ---------------------------------------------------------------------------

fn rust_reqwest(req: &Request) -> String {
    let (url, _) = url_of(req);
    // reqwest 0.13 ships without the `form` and `multipart` features, so enable what the body uses.
    let features = match &req.body {
        Body::FormData(_) => "\"multipart\"",
        Body::UrlEncoded(_) => "\"form\"",
        _ => "",
    };
    let reqwest_dep = if features.is_empty() {
        "reqwest = \"0.13\"".to_string()
    } else {
        format!("reqwest = {{ version = \"0.13\", features = [{features}] }}")
    };
    let mut out = format!(
        "// Cargo.toml: {reqwest_dep}, tokio = {{ version = \"1\", features = [\"macros\", \"rt-multi-thread\"] }}\n\n"
    );
    out.push_str("#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n");
    let mut chain = String::new();
    match &req.body {
        Body::FormData(kvs) => {
            out.push_str("    let form = reqwest::multipart::Form::new()\n");
            for (k, v) in enabled_pairs(kvs) {
                out.push_str(&format!("        .text({}, {})\n", rs(k), rs(v)));
            }
            out.push_str("    ;\n");
            chain.push_str("\n        .multipart(form)");
        }
        Body::UrlEncoded(kvs) => {
            let pairs = enabled_pairs(kvs);
            if !pairs.is_empty() {
                let items: Vec<String> = pairs
                    .iter()
                    .map(|(k, v)| format!("({}, {})", rs(k), rs(v)))
                    .collect();
                chain.push_str(&format!("\n        .form(&[{}])", items.join(", ")));
            }
        }
        Body::Raw { text, .. } => chain.push_str(&format!("\n        .body({})", rs(text))),
        Body::None => {}
    }
    out.push_str("    let client = reqwest::Client::new();\n");
    out.push_str(&format!(
        "    let response = client\n        .request(reqwest::Method::{}, {})\n",
        req.method.as_str(),
        rs(&url)
    ));
    for (k, v) in http::effective_headers(req) {
        out.push_str(&format!("        .header({}, {})\n", rs(&k), rs(&v)));
    }
    let chain = chain.trim_start_matches('\n');
    if !chain.is_empty() {
        out.push_str(&format!("        {chain}\n"));
    }
    out.push_str("        .send()\n        .await?;\n");
    out.push_str("    println!(\"{}\", response.text().await?);\n    Ok(())\n}\n");
    out
}

// ---------------------------------------------------------------------------
// Go net/http
// ---------------------------------------------------------------------------

fn go_net_http(req: &Request) -> String {
    let (url, _) = url_of(req);
    let mut imports = vec!["\"fmt\"", "\"io\"", "\"net/http\""];
    let mut setup = String::new();
    let body_arg = match &req.body {
        Body::None => "nil".to_string(),
        Body::Raw { text, .. } => {
            imports.push("\"strings\"");
            format!("strings.NewReader({})", dq(text))
        }
        Body::UrlEncoded(kvs) => {
            imports.push("\"strings\"");
            format!("strings.NewReader({})", dq(&encode_pairs(&enabled_pairs(kvs))))
        }
        Body::FormData(kvs) => {
            imports.push("\"bytes\"");
            imports.push("\"mime/multipart\"");
            setup.push_str("\tvar buf bytes.Buffer\n\twriter := multipart.NewWriter(&buf)\n");
            for (k, v) in enabled_pairs(kvs) {
                setup.push_str(&format!("\t_ = writer.WriteField({}, {})\n", dq(k), dq(v)));
            }
            setup.push_str("\t_ = writer.Close()\n\n");
            "&buf".to_string()
        }
    };
    imports.sort();

    let mut out = String::from("package main\n\nimport (\n");
    for i in &imports {
        out.push_str(&format!("\t{i}\n"));
    }
    out.push_str(")\n\nfunc main() {\n");
    out.push_str(&setup);
    out.push_str(&format!(
        "\treq, err := http.NewRequest({}, {}, {})\n\tif err != nil {{\n\t\tpanic(err)\n\t}}\n",
        dq(req.method.as_str()),
        dq(&url),
        body_arg
    ));
    if matches!(req.body, Body::FormData(_)) {
        out.push_str("\treq.Header.Set(\"Content-Type\", writer.FormDataContentType())\n");
    }
    for (k, v) in http::effective_headers(req) {
        if matches!(req.body, Body::FormData(_)) && k.eq_ignore_ascii_case("content-type") {
            continue;
        }
        out.push_str(&format!("\treq.Header.Set({}, {})\n", dq(&k), dq(&v)));
    }
    out.push_str(
        "\n\tres, err := http.DefaultClient.Do(req)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tdefer res.Body.Close()\n\n\tbody, err := io.ReadAll(res.Body)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tfmt.Println(string(body))\n}\n",
    );
    out
}

// ---------------------------------------------------------------------------
// HTTPie
// ---------------------------------------------------------------------------

fn httpie(req: &Request) -> String {
    let (url, _) = url_of(req);
    let mut parts = vec![format!(
        "http --ignore-stdin {} {}",
        req.method.as_str(),
        sh_quote(&url)
    )];
    for (k, v) in http::effective_headers(req) {
        parts.push(sh_quote(&format!("{k}:{v}")));
    }
    match &req.body {
        Body::None => {}
        Body::Raw { text, .. } => parts.push(format!("--raw {}", sh_quote(text))),
        Body::UrlEncoded(kvs) => {
            parts.push("--form".into());
            for (k, v) in enabled_pairs(kvs) {
                parts.push(sh_quote(&format!("{k}={v}")));
            }
        }
        Body::FormData(kvs) => {
            parts.push("--multipart".into());
            for (k, v) in enabled_pairs(kvs) {
                parts.push(sh_quote(&format!("{k}={v}")));
            }
        }
    }
    parts.join(" \\\n  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curl;
    use crate::model::{Auth, KeyValue, Method, RawLanguage, Request};

    fn req(method: Method, url: &str) -> Request {
        Request {
            method,
            url: url.into(),
            ..Default::default()
        }
    }

    #[test]
    fn curl_delegates_to_to_curl() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"a\":\"it's\"}".into(),
            },
            ..req(Method::Post, "https://x.test/p?q=1")
        };
        assert_eq!(generate(&r, Language::Curl), curl::to_curl(&r));
    }

    #[test]
    fn every_language_produces_output() {
        let r = Request {
            headers: vec![KeyValue::new("X-A", "1")],
            auth: Auth::Bearer { token: "t".into() },
            body: Body::UrlEncoded(vec![KeyValue::new("k", "v")]),
            ..req(Method::Post, "https://x.test/p")
        };
        for lang in Language::ALL {
            assert!(!generate(&r, lang).trim().is_empty(), "{lang}");
        }
    }

    #[test]
    fn python_escapes_quotes_and_control_chars() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "say \"hi\"\n\u{1}\\".into(),
            },
            ..req(Method::Post, "https://x.test/")
        };
        let out = generate(&r, Language::PythonRequests);
        assert!(out.contains(r#"payload = "say \"hi\"\n\u0001\\""#), "{out}");
        assert!(out.contains("requests.request(\"POST\", url, headers=headers, data=payload)"));
    }

    #[test]
    fn python_form_and_no_body() {
        let f = Request {
            body: Body::FormData(vec![KeyValue::new("title", "x")]),
            ..req(Method::Post, "https://x.test/")
        };
        let out = generate(&f, Language::PythonRequests);
        assert!(out.contains("files = [\n    (\"title\", (None, \"x\")),\n]"));
        let g = req(Method::Get, "https://x.test/");
        assert!(!generate(&g, Language::PythonRequests).contains("data="));
    }

    #[test]
    fn javascript_fetch_form_and_json_escaping() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"q\":\"a\\\\b\"}".into(),
            },
            ..req(Method::Put, "https://x.test/j")
        };
        let out = generate(&r, Language::JavaScriptFetch);
        assert!(out.contains("method: \"PUT\""));
        assert!(out.contains("\"Content-Type\": \"application/json\""));
        assert!(out.contains("body: body,"));

        let f = Request {
            body: Body::FormData(vec![KeyValue::new("a", "1")]),
            ..req(Method::Post, "https://x.test/f")
        };
        let out = generate(&f, Language::JavaScriptFetch);
        assert!(out.contains("form.append(\"a\", \"1\");"));
        assert!(!out.contains("Content-Type"));
    }

    #[test]
    fn axios_lowercase_method_and_auth_header() {
        let r = Request {
            auth: Auth::Basic {
                username: "u".into(),
                password: "p".into(),
            },
            ..req(Method::Delete, "https://x.test/d")
        };
        let out = generate(&r, Language::NodeAxios);
        assert!(out.contains("method: \"delete\""));
        assert!(out.contains("\"Authorization\": \"Basic dTpw\""));
        assert!(!out.contains("data:"));
    }

    #[test]
    fn axios_multipart_uses_form_data_headers() {
        let r = Request {
            body: Body::FormData(vec![KeyValue::new("f", "v")]),
            ..req(Method::Post, "https://x.test/m")
        };
        let out = generate(&r, Language::NodeAxios);
        assert!(out.contains("require(\"form-data\")"));
        assert!(out.contains("...data.getHeaders()"));
        assert!(out.contains("data.append(\"f\", \"v\");"));
    }

    #[test]
    fn rust_control_chars_use_valid_rust_escapes() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "\u{1b}[0m\u{8}\t\"".into(),
            },
            ..req(Method::Post, "https://x.test/r")
        };
        let out = generate(&r, Language::RustReqwest);
        assert!(out.contains(r#".body("\u{1b}[0m\u{8}\t\"")"#), "{out}");
        assert!(out.contains("reqwest::Method::POST"));
        assert!(!out.contains("\\b"));
    }

    #[test]
    fn rust_form_and_multipart() {
        let f = Request {
            body: Body::UrlEncoded(vec![KeyValue::new("a", "b c")]),
            ..req(Method::Post, "https://x.test/")
        };
        assert!(generate(&f, Language::RustReqwest).contains(".form(&[(\"a\", \"b c\")])"));
        let m = Request {
            body: Body::FormData(vec![KeyValue::new("a", "b")]),
            ..req(Method::Post, "https://x.test/")
        };
        let out = generate(&m, Language::RustReqwest);
        assert!(out.contains(".text(\"a\", \"b\")"));
        assert!(out.contains(".multipart(form)"));
    }

    #[test]
    fn go_escapes_and_imports_match_usage() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"x\":\"\\u0007\"}".into(),
            },
            ..req(Method::Post, "https://x.test/g")
        };
        let out = generate(&r, Language::GoNetHttp);
        assert!(out.contains("\"strings\""));
        assert!(!out.contains("\"bytes\""));
        assert!(out.contains("strings.NewReader(\"{\\\"x\\\":\\\"\\\\u0007\\\"}\")"));

        let none = generate(&req(Method::Get, "https://x.test/"), Language::GoNetHttp);
        assert!(!none.contains("\"strings\""));
        assert!(none.contains("http.NewRequest(\"GET\", \"https://x.test/\", nil)"));

        let m = Request {
            body: Body::FormData(vec![KeyValue::new("a", "b")]),
            ..req(Method::Post, "https://x.test/")
        };
        let out = generate(&m, Language::GoNetHttp);
        assert!(out.contains("\"mime/multipart\""));
        assert!(out.contains("writer.FormDataContentType()"));
    }

    #[test]
    fn httpie_quoting_and_body_modes() {
        let r = Request {
            headers: vec![KeyValue::new("X-Note", "it's")],
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "a'b".into(),
            },
            ..req(Method::Patch, "https://x.test/h")
        };
        let out = generate(&r, Language::Httpie);
        assert!(out.starts_with("http --ignore-stdin PATCH 'https://x.test/h'"));
        assert!(out.contains("'X-Note:it'\\''s'"));
        assert!(out.contains("--raw 'a'\\''b'"));

        let f = Request {
            body: Body::UrlEncoded(vec![KeyValue::new("k", "v w")]),
            ..req(Method::Post, "https://x.test/")
        };
        let out = generate(&f, Language::Httpie);
        assert!(out.contains("--form \\\n  'k=v w'"));
    }

    #[test]
    fn http_raw_host_with_non_default_port_and_path_query() {
        let r = Request {
            params: vec![KeyValue::new("q", "a b")],
            ..req(Method::Get, "http://localhost:8080/api/v1")
        };
        let out = generate(&r, Language::HttpRaw);
        assert!(
            out.starts_with("GET /api/v1?q=a+b HTTP/1.1\r\nHost: localhost:8080\r\n"),
            "{out}"
        );
        assert!(out.ends_with("\r\n\r\n"));
    }

    #[test]
    fn http_raw_default_port_omitted_and_content_length() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{}".into(),
            },
            ..req(Method::Post, "https://x.test:443/p")
        };
        let out = generate(&r, Language::HttpRaw);
        assert!(out.starts_with("POST /p HTTP/1.1\r\nHost: x.test\r\n"), "{out}");
        assert!(out.contains("Content-Type: application/json\r\n"));
        assert!(out.contains("Content-Length: 2\r\n"));
        assert!(out.ends_with("\r\n\r\n{}"));
    }

    #[test]
    fn http_raw_multipart_sets_boundary_header() {
        let r = Request {
            body: Body::FormData(vec![KeyValue::new("a", "1")]),
            ..req(Method::Post, "https://x.test/up")
        };
        let out = generate(&r, Language::HttpRaw);
        assert!(out.contains(&format!(
            "Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n"
        )));
        assert!(out.contains("Content-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n"));
        assert!(out.ends_with(&format!("--{BOUNDARY}--\r\n")));
    }

    #[test]
    fn invalid_url_falls_back_to_raw_string() {
        let r = req(Method::Get, "http://[bad");
        assert!(generate(&r, Language::Curl).contains("'http://[bad'"));
        assert!(generate(&r, Language::PythonRequests).contains("url = \"http://[bad\""));
        assert!(generate(&r, Language::HttpRaw).starts_with("GET http://[bad HTTP/1.1\r\n"));
    }

    #[test]
    fn bearer_and_disabled_headers_reach_snippets() {
        let mut h = KeyValue::new("X-Off", "1");
        h.enabled = false;
        let r = Request {
            headers: vec![h],
            auth: Auth::Bearer { token: "abc".into() },
            ..req(Method::Get, "https://x.test/")
        };
        for lang in Language::ALL {
            let out = generate(&r, lang);
            assert!(out.contains("Bearer abc"), "{lang}: {out}");
            assert!(!out.contains("X-Off"), "{lang}");
        }
    }

    #[test]
    fn curl_snippet_round_trips_through_parser() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"n\":\"O'Brien\"}".into(),
            },
            auth: Auth::Bearer { token: "x".into() },
            ..req(Method::Post, "https://x.test/rt?z=1")
        };
        let back = curl::parse_curl(&generate(&r, Language::Curl)).unwrap();
        assert_eq!(back.body, r.body);
        assert_eq!(back.auth, r.auth);
        assert_eq!(back.method, Method::Post);
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    use crate::model::{KeyValue, Method, RawLanguage, Request};

    #[test]
    fn fetch_omits_body_on_get() {
        let req = Request {
            url: "https://x.test/".into(),
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "x".into(),
            },
            ..Default::default()
        };
        let code = generate(&req, Language::JavaScriptFetch);
        assert!(!code.contains("body:"), "{code}");
        assert!(code.contains("omitted"), "{code}");
    }

    #[test]
    fn python_keeps_repeated_form_keys() {
        let req = Request {
            method: Method::Post,
            url: "https://x.test/".into(),
            body: Body::UrlEncoded(vec![KeyValue::new("tag", "a"), KeyValue::new("tag", "b")]),
            ..Default::default()
        };
        let code = generate(&req, Language::PythonRequests);
        assert!(
            code.contains(r#"("tag", "a")"#) && code.contains(r#"("tag", "b")"#),
            "{code}"
        );
    }

    #[test]
    fn rust_cargo_line_enables_form_features() {
        let req = Request {
            method: Method::Post,
            url: "https://x.test/".into(),
            body: Body::FormData(vec![KeyValue::new("k", "v")]),
            ..Default::default()
        };
        let code = generate(&req, Language::RustReqwest);
        assert!(code.contains(r#"features = ["multipart"]"#), "{code}");
    }

    #[test]
    fn raw_multipart_escapes_field_names() {
        let req = Request {
            method: Method::Post,
            url: "https://x.test/".into(),
            body: Body::FormData(vec![KeyValue::new("a\"b", "v")]),
            ..Default::default()
        };
        let body = encoded_body(&req).unwrap();
        assert!(body.contains(r#"name="a%22b""#), "{body}");
    }
}
