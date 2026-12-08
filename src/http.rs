//! Building and sending HTTP requests. Callers resolve variables first (`vars::resolve_request`).

use std::time::{Duration, Instant};

use base64::Engine;

use crate::model::{Auth, Body, Request, Response};

/// Full URL: `req.url` (scheme defaults to http:// when missing) plus enabled `params`
/// plus an `ApiKey` auth placed in the query.
pub fn build_url(req: &Request) -> Result<url::Url, String> {
    let raw = req.url.trim();
    if raw.is_empty() {
        return Err("URL is empty".into());
    }
    let with_scheme = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    let mut url = url::Url::parse(&with_scheme).map_err(|e| format!("Invalid URL: {e}"))?;
    {
        let extra: Vec<(String, String)> = req
            .params
            .iter()
            .filter(|p| p.enabled && !p.key.is_empty())
            .map(|p| (p.key.clone(), p.value.clone()))
            .chain(match &req.auth {
                Auth::ApiKey {
                    key,
                    value,
                    in_header: false,
                } if !key.is_empty() => Some((key.clone(), value.clone())),
                _ => None,
            })
            .collect();
        if !extra.is_empty() {
            let mut q = url.query_pairs_mut();
            for (k, v) in extra {
                q.append_pair(&k, &v);
            }
        }
    }
    Ok(url)
}

/// Headers actually sent: enabled user headers, plus auth header and a Content-Type
/// derived from the body when the user did not set one. Used by `send`, cURL export and codegen.
pub fn effective_headers(req: &Request) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = req
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.is_empty())
        .map(|h| (h.key.clone(), h.value.clone()))
        .collect();
    let has = |hs: &[(String, String)], name: &str| hs.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));

    match &req.auth {
        Auth::Bearer { token } if !has(&headers, "authorization") => {
            headers.push(("Authorization".into(), format!("Bearer {token}")));
        }
        Auth::Basic { username, password } if !has(&headers, "authorization") => {
            let enc = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
            headers.push(("Authorization".into(), format!("Basic {enc}")));
        }
        Auth::ApiKey {
            key,
            value,
            in_header: true,
        } if !key.is_empty() && !has(&headers, key) => {
            headers.push((key.clone(), value.clone()));
        }
        _ => {}
    }

    if !has(&headers, "content-type") {
        let ct = match &req.body {
            Body::Raw { language, .. } => Some(language.content_type()),
            Body::UrlEncoded(_) => Some("application/x-www-form-urlencoded"),
            // multipart boundary is set by the client library
            Body::FormData(_) | Body::None => None,
        };
        if let Some(ct) = ct {
            headers.push(("Content-Type".into(), ct.into()));
        }
    }
    headers
}

/// Largest response body kept in memory; bigger responses are rejected instead of buffered.
pub const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;

/// A connection that cannot be opened within this time fails.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest silence (no bytes received) tolerated while waiting for a response.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("RapidPost/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
}

fn describe_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("Request timed out: {e}")
    } else {
        format!("{e}")
    }
}

/// Send an already-resolved request.
pub async fn send(req: Request) -> Result<Response, String> {
    let url = build_url(&req)?;
    let method = reqwest::Method::from_bytes(req.method.as_str().as_bytes()).map_err(|e| e.to_string())?;
    let headers = effective_headers(&req);
    let mut builder = client()?.request(method, url);
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    // Consume the body by value so a large raw payload is not copied.
    builder = match req.body {
        Body::None => builder,
        Body::Raw { text, .. } => builder.body(text),
        Body::UrlEncoded(kvs) => {
            let pairs: Vec<(&str, &str)> = kvs
                .iter()
                .filter(|k| k.enabled)
                .map(|k| (k.key.as_str(), k.value.as_str()))
                .collect();
            builder.form(&pairs)
        }
        Body::FormData(kvs) => {
            let mut form = reqwest::multipart::Form::new();
            for kv in kvs.into_iter().filter(|k| k.enabled) {
                form = form.text(kv.key, kv.value);
            }
            builder.multipart(form)
        }
    };

    let start = Instant::now();
    let mut resp = builder.send().await.map_err(|e| describe_error(&e))?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| describe_error(&e))? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(format!(
                "Response body exceeds the {} MB limit",
                MAX_BODY_BYTES / (1024 * 1024)
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Response {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        headers,
        body,
        elapsed_ms: start.elapsed().as_millis(),
        url: final_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyValue, RawLanguage};

    #[test]
    fn url_merges_params_and_apikey() {
        let req = Request {
            url: "example.com/a?x=1".into(),
            params: vec![KeyValue::new("y", "2 3")],
            auth: Auth::ApiKey {
                key: "k".into(),
                value: "v".into(),
                in_header: false,
            },
            ..Default::default()
        };
        assert_eq!(
            build_url(&req).unwrap().as_str(),
            "http://example.com/a?x=1&y=2+3&k=v"
        );
    }

    #[test]
    fn headers_add_auth_and_content_type() {
        let req = Request {
            auth: Auth::Basic {
                username: "u".into(),
                password: "p".into(),
            },
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{}".into(),
            },
            ..Default::default()
        };
        let h = effective_headers(&req);
        assert!(h.contains(&("Authorization".into(), "Basic dTpw".into())));
        assert!(h.contains(&("Content-Type".into(), "application/json".into())));
    }
}

/// Live network checks against httpbin.org. Ignored by default; run with
/// `cargo test --lib http::network -- --ignored`.
#[cfg(test)]
mod network {
    use super::*;
    use crate::model::{KeyValue, Method, RawLanguage};

    fn json_of(resp: &Response) -> serde_json::Value {
        serde_json::from_slice(&resp.body).expect("httpbin returns JSON")
    }

    #[tokio::test]
    #[ignore = "needs network access to httpbin.org"]
    async fn get_with_params() {
        let req = Request {
            url: "https://httpbin.org/get".into(),
            params: vec![KeyValue::new("a", "1 2"), KeyValue::new("b", "x")],
            ..Default::default()
        };
        let resp = send(req).await.expect("GET succeeds");
        assert_eq!(resp.status, 200);
        let j = json_of(&resp);
        assert_eq!(j["args"]["a"], "1 2");
        assert_eq!(j["args"]["b"], "x");
    }

    #[tokio::test]
    #[ignore = "needs network access to httpbin.org"]
    async fn post_json_body() {
        let req = Request {
            method: Method::Post,
            url: "https://httpbin.org/post".into(),
            body: Body::Raw {
                language: RawLanguage::Json,
                text: r#"{"name":"rapid \"q\""}"#.into(),
            },
            ..Default::default()
        };
        let resp = send(req).await.expect("POST succeeds");
        assert_eq!(resp.status, 200);
        let j = json_of(&resp);
        assert_eq!(j["json"]["name"], "rapid \"q\"");
        assert_eq!(j["headers"]["Content-Type"], "application/json");
    }

    #[tokio::test]
    #[ignore = "needs network access to httpbin.org"]
    async fn basic_auth_ok_and_wrong_password() {
        let ok = Request {
            url: "https://httpbin.org/basic-auth/user/pass".into(),
            auth: Auth::Basic {
                username: "user".into(),
                password: "pass".into(),
            },
            ..Default::default()
        };
        let resp = send(ok).await.expect("auth request succeeds");
        assert_eq!(resp.status, 200);
        assert_eq!(json_of(&resp)["authenticated"], true);

        let bad = Request {
            url: "https://httpbin.org/basic-auth/user/pass".into(),
            auth: Auth::Basic {
                username: "user".into(),
                password: "wrong".into(),
            },
            ..Default::default()
        };
        assert_eq!(send(bad).await.expect("request completes").status, 401);
    }
}

#[cfg(test)]
mod limits {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn oversized_response_body_is_rejected() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 60000000\r\n\r\n");
                let chunk = vec![b'a'; 1 << 20];
                for _ in 0..60 {
                    if stream.write_all(&chunk).is_err() {
                        break;
                    }
                }
            }
        });
        let req = Request {
            url: format!("http://127.0.0.1:{port}/"),
            ..Default::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let err = rt.block_on(send(req)).expect_err("body over the cap must fail");
        assert!(err.contains("limit"), "{err}");
    }
}
