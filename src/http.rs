//! Building and sending HTTP requests. Callers resolve variables first (`vars::resolve_request`).

use std::time::Instant;

use base64::Engine;

use crate::model::{Auth, Body, Request, Response};

/// Full URL: `req.url` (scheme defaults to http:// when missing) plus enabled `params`
/// plus an `ApiKey` auth placed in the query.
pub fn build_url(req: &Request) -> Result<url::Url, String> {
    let raw = req.url.trim();
    if raw.is_empty() {
        return Err("URL is empty".into());
    }
    let with_scheme = if raw.contains("://") { raw.to_string() } else { format!("http://{raw}") };
    let mut url = url::Url::parse(&with_scheme).map_err(|e| format!("Invalid URL: {e}"))?;
    {
        let extra: Vec<(String, String)> = req
            .params
            .iter()
            .filter(|p| p.enabled && !p.key.is_empty())
            .map(|p| (p.key.clone(), p.value.clone()))
            .chain(match &req.auth {
                Auth::ApiKey { key, value, in_header: false } if !key.is_empty() => {
                    Some((key.clone(), value.clone()))
                }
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
        Auth::ApiKey { key, value, in_header: true } if !key.is_empty() && !has(&headers, key) => {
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

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("RapidPost/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|e| e.to_string())
}

/// Send an already-resolved request.
pub async fn send(req: Request) -> Result<Response, String> {
    let url = build_url(&req)?;
    let method = reqwest::Method::from_bytes(req.method.as_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut builder = client()?.request(method, url);
    for (k, v) in effective_headers(&req) {
        builder = builder.header(k, v);
    }
    builder = match &req.body {
        Body::None => builder,
        Body::Raw { text, .. } => builder.body(text.clone()),
        Body::UrlEncoded(kvs) => {
            let pairs: Vec<(&str, &str)> =
                kvs.iter().filter(|k| k.enabled).map(|k| (k.key.as_str(), k.value.as_str())).collect();
            builder.form(&pairs)
        }
        Body::FormData(kvs) => {
            let mut form = reqwest::multipart::Form::new();
            for kv in kvs.iter().filter(|k| k.enabled) {
                form = form.text(kv.key.clone(), kv.value.clone());
            }
            builder.multipart(form)
        }
    };

    let start = Instant::now();
    let resp = builder.send().await.map_err(|e| format!("{e}"))?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let body = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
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
            auth: Auth::ApiKey { key: "k".into(), value: "v".into(), in_header: false },
            ..Default::default()
        };
        assert_eq!(build_url(&req).unwrap().as_str(), "http://example.com/a?x=1&y=2+3&k=v");
    }

    #[test]
    fn headers_add_auth_and_content_type() {
        let req = Request {
            auth: Auth::Basic { username: "u".into(), password: "p".into() },
            body: Body::Raw { language: RawLanguage::Json, text: "{}".into() },
            ..Default::default()
        };
        let h = effective_headers(&req);
        assert!(h.contains(&("Authorization".into(), "Basic dTpw".into())));
        assert!(h.contains(&("Content-Type".into(), "application/json".into())));
    }
}
