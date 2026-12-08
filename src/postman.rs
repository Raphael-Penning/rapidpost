//! Postman Collection v2.0/v2.1 and environment JSON import/export.
//!
//! Import is tolerant: unknown keys are ignored, missing keys default, malformed nodes are
//! skipped instead of failing. A request with an HTTP method RapidPost cannot send fails the
//! whole import, because importing it as another method would change the request.
//! Export always writes Postman Collection v2.1.
//!
//! Notes on the mapping:
//! - Query parameters end up in `Request::params`; the URL string never carries a query part.
//! - The model has no collection-level auth, so collection/folder auth is pushed down into
//!   requests that do not set their own (`type` missing or `inherit`). `noauth` is explicit.
//! - Ids are preserved through `info._postman_id` and item `id` fields when they are UUIDs.
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::model::{Auth, Body, Collection, Environment, Item, KeyValue, Method, RawLanguage, Request};
use crate::vars;

const SCHEMA_V21: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

/// Import a Postman Collection (v2.0 or v2.1) JSON document.
pub fn import_collection(json: &str) -> Result<Collection, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("Invalid JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or("Not a Postman collection: the top-level JSON value must be an object.")?;
    let info = obj.get("info").and_then(Value::as_object);
    let item_list = obj.get("item");
    if info.is_none() && !item_list.is_some_and(Value::is_array) {
        return Err(
            "Not a Postman collection: expected an \"info\" object or an \"item\" array \
                    (Postman Collection v2.0 or v2.1)."
                .into(),
        );
    }

    let id = info
        .and_then(|i| i.get("_postman_id"))
        .and_then(parse_uuid)
        .unwrap_or_else(Uuid::new_v4);
    let name = text_or(info.and_then(|i| i.get("name")), "Imported collection");
    let inherited = parse_auth(obj.get("auth")).unwrap_or(Auth::None);
    let variables = kvs(obj.get("variable"));
    let items = import_items(item_list, &inherited)?;
    Ok(Collection {
        id,
        name,
        items,
        variables,
    })
}

/// Export as Postman Collection v2.1 JSON (pretty-printed).
pub fn export_collection(c: &Collection) -> String {
    let items: Vec<Value> = c.items.iter().map(export_item).collect();
    let variables: Vec<Value> = c.variables.iter().map(export_kv).collect();
    let doc = json!({
        "info": {
            "_postman_id": c.id.to_string(),
            "name": c.name,
            "schema": SCHEMA_V21,
        },
        "item": items,
        "variable": variables,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// Import a Postman environment JSON document (`{name, values: [...]}`).
pub fn import_environment(json: &str) -> Result<Environment, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("Invalid JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or("Not a Postman environment: the top-level value must be an object.")?;
    let values = obj
        .get("values")
        .and_then(Value::as_array)
        .ok_or("Not a Postman environment: expected a \"values\" array.")?;
    Ok(Environment {
        id: obj.get("id").and_then(parse_uuid).unwrap_or_else(Uuid::new_v4),
        name: text_or(obj.get("name"), "Imported environment"),
        variables: values.iter().filter_map(kv_from).collect(),
    })
}

/// Export as Postman environment JSON (pretty-printed).
pub fn export_environment(e: &Environment) -> String {
    let values: Vec<Value> = e
        .variables
        .iter()
        .map(|kv| {
            json!({
                "key": kv.key,
                "value": kv.value,
                "enabled": kv.enabled,
                "type": "default",
            })
        })
        .collect();
    let doc = json!({
        "id": e.id.to_string(),
        "name": e.name,
        "values": values,
        "_postman_variable_scope": "environment",
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Import helpers
// ---------------------------------------------------------------------------

fn import_items(list: Option<&Value>, inherited: &Auth) -> Result<Vec<Item>, String> {
    let Some(arr) = list.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut items = Vec::new();
    for v in arr {
        if let Some(item) = import_item(v, inherited)? {
            items.push(item);
        }
    }
    Ok(items)
}

/// Fails on a method RapidPost cannot send (CONNECT, TRACE, custom verbs): importing it as
/// GET would send a different request than the collection describes.
fn check_method(name: &str, req: &Value) -> Result<(), String> {
    match req.get("method").and_then(Value::as_str) {
        Some(m) if !m.trim().is_empty() && Method::parse(m).is_none() => Err(format!(
            "Unsupported HTTP method \"{m}\" in request \"{name}\" (RapidPost supports GET, POST, PUT, PATCH, DELETE, HEAD and OPTIONS)."
        )),
        _ => Ok(()),
    }
}

fn import_item(v: &Value, inherited: &Auth) -> Result<Option<Item>, String> {
    let Some(obj) = v.as_object() else {
        return Ok(None);
    };
    let id = obj.get("id").and_then(parse_uuid).unwrap_or_else(Uuid::new_v4);
    let name = text_or(obj.get("name"), "Untitled");
    if let Some(req) = obj.get("request") {
        return match req {
            Value::String(_) => Ok(Some(Item::Request(import_request(id, name, req, inherited)))),
            Value::Object(_) => {
                check_method(&name, req)?;
                Ok(Some(Item::Request(import_request(id, name, req, inherited))))
            }
            _ => Ok(None),
        };
    }
    // A folder: an item node with a nested `item` array and no `request`.
    let Some(children) = obj.get("item").filter(|c| c.is_array()) else {
        return Ok(None);
    };
    let auth = parse_auth(obj.get("auth")).unwrap_or_else(|| inherited.clone());
    Ok(Some(Item::Folder {
        id,
        name,
        items: import_items(Some(children), &auth)?,
    }))
}

fn import_request(id: Uuid, name: String, req: &Value, inherited: &Auth) -> Request {
    // Shorthand form: `"request": "https://..."` means a GET with no extras.
    if let Value::String(url) = req {
        let (url, params) = split_url(url);
        return Request {
            id,
            name,
            method: Method::Get,
            url,
            params,
            headers: Vec::new(),
            body: Body::None,
            auth: inherited.clone(),
        };
    }
    let (url, params) = parse_url(req.get("url"));
    Request {
        id,
        name,
        method: Method::parse(&text(req.get("method"))).unwrap_or_default(),
        url,
        params,
        headers: kvs(req.get("header")),
        body: parse_body(req.get("body")),
        auth: parse_auth(req.get("auth")).unwrap_or_else(|| inherited.clone()),
    }
}

/// Returns (URL without query, query parameters). Prefers `url.raw`; falls back to parts.
/// When `url.query` is present it is authoritative for the parameters (it keeps disabled rows).
fn parse_url(v: Option<&Value>) -> (String, Vec<KeyValue>) {
    match v {
        Some(Value::String(s)) => split_url(s),
        Some(Value::Object(o)) => {
            let raw = match o.get("raw").and_then(Value::as_str) {
                Some(r) if !r.trim().is_empty() => r.to_string(),
                _ => url_from_parts(o),
            };
            let (base, raw_query) = split_query(&raw);
            let params = match o.get("query").and_then(Value::as_array) {
                Some(list) => list.iter().filter_map(kv_from).collect(),
                None => query_pairs(raw_query),
            };
            (base.to_string(), params)
        }
        _ => (String::new(), Vec::new()),
    }
}

fn split_url(raw: &str) -> (String, Vec<KeyValue>) {
    let (base, query) = split_query(raw);
    (base.to_string(), query_pairs(query))
}

/// Splits `raw` into (base, query). A fragment (`#...`) is dropped because the model has none.
fn split_query(raw: &str) -> (&str, &str) {
    let no_fragment = raw.split('#').next().unwrap_or("");
    match no_fragment.split_once('?') {
        Some((base, query)) => (base, query),
        None => (no_fragment, ""),
    }
}

/// Query rows with percent-encoding decoded, so `build_url` encodes each value only once.
fn query_pairs(query: &str) -> Vec<KeyValue> {
    url::form_urlencoded::parse(query.as_bytes())
        .map(|(k, v)| KeyValue::new(k.into_owned(), v.into_owned()))
        .collect()
}

fn url_from_parts(o: &Map<String, Value>) -> String {
    let mut s = String::new();
    if let Some(p) = o
        .get("protocol")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
    {
        s.push_str(p);
        s.push_str("://");
    }
    s.push_str(&join_parts(o.get("host"), "."));
    let port = text(o.get("port"));
    if !port.is_empty() {
        s.push(':');
        s.push_str(&port);
    }
    let path = join_parts(o.get("path"), "/");
    if !path.is_empty() {
        s.push('/');
        s.push_str(&path);
    }
    s
}

fn join_parts(v: Option<&Value>, sep: &str) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|i| text(Some(i)))
            .filter(|s| !s.is_empty())
            .collect::<Vec<String>>()
            .join(sep),
        _ => String::new(),
    }
}

fn parse_body(v: Option<&Value>) -> Body {
    let Some(o) = v.and_then(Value::as_object) else {
        return Body::None;
    };
    match o.get("mode").and_then(Value::as_str).unwrap_or("") {
        "raw" => {
            let language = o
                .get("options")
                .and_then(|x| x.get("raw"))
                .and_then(|x| x.get("language"))
                .and_then(Value::as_str)
                .map(parse_language)
                .unwrap_or(RawLanguage::Text);
            Body::Raw {
                language,
                text: text(o.get("raw")),
            }
        }
        "urlencoded" => Body::UrlEncoded(kvs(o.get("urlencoded"))),
        "formdata" => Body::FormData(
            o.get("formdata")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter(|f| text(f.get("type")) != "file")
                        .filter_map(kv_from)
                        .collect()
                })
                .unwrap_or_default(),
        ),
        "graphql" => Body::Raw {
            language: RawLanguage::Json,
            text: graphql_to_json(o.get("graphql")),
        },
        _ => Body::None,
    }
}

/// GraphQL bodies become a raw JSON document `{"query": ..., "variables": ...}`.
/// Postman stores `variables` as a JSON string; it is parsed when possible.
fn graphql_to_json(v: Option<&Value>) -> String {
    let query = text(v.and_then(|g| g.get("query")));
    let variables = match v.and_then(|g| g.get("variables")) {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.clone()))
        }
        Some(obj @ Value::Object(_)) => obj.clone(),
        _ => json!({}),
    };
    serde_json::to_string_pretty(&json!({"query": query, "variables": variables})).unwrap_or_default()
}

fn parse_language(s: &str) -> RawLanguage {
    match s.trim().to_ascii_lowercase().as_str() {
        "json" => RawLanguage::Json,
        "xml" => RawLanguage::Xml,
        "html" => RawLanguage::Html,
        "javascript" | "js" => RawLanguage::JavaScript,
        _ => RawLanguage::Text,
    }
}

/// `None` means "no auth set here" (inherit). `Some(Auth::None)` is an explicit `noauth`.
/// Unsupported auth types (oauth2, digest, ...) are treated as explicit none.
fn parse_auth(v: Option<&Value>) -> Option<Auth> {
    let o = v?.as_object()?;
    match o.get("type").and_then(Value::as_str).unwrap_or("") {
        "" | "inherit" => None,
        "noauth" => Some(Auth::None),
        "bearer" => Some(Auth::Bearer {
            token: auth_param(o, "bearer", "token"),
        }),
        "basic" => Some(Auth::Basic {
            username: auth_param(o, "basic", "username"),
            password: auth_param(o, "basic", "password"),
        }),
        "apikey" => Some(Auth::ApiKey {
            key: auth_param(o, "apikey", "key"),
            value: auth_param(o, "apikey", "value"),
            in_header: auth_param(o, "apikey", "in") != "query",
        }),
        _ => Some(Auth::None),
    }
}

/// Reads one parameter of an auth section. Accepts the v2.1 array form
/// (`[{key, value}]`) and the v2.0 object form (`{key: value}`).
fn auth_param(o: &Map<String, Value>, section: &str, key: &str) -> String {
    match o.get(section) {
        Some(Value::Array(items)) => items
            .iter()
            .find(|i| i.get("key").and_then(Value::as_str) == Some(key))
            .map(|i| text(i.get("value")))
            .unwrap_or_default(),
        Some(Value::Object(m)) => text(m.get(key)),
        _ => String::new(),
    }
}

fn kv_from(v: &Value) -> Option<KeyValue> {
    let o = v.as_object()?;
    let enabled = match o.get("enabled").and_then(Value::as_bool) {
        Some(e) => e,
        None => !o.get("disabled").and_then(Value::as_bool).unwrap_or(false),
    };
    Some(KeyValue {
        enabled,
        key: text(o.get("key")),
        value: text(o.get("value")),
    })
}

fn kvs(v: Option<&Value>) -> Vec<KeyValue> {
    v.and_then(Value::as_array)
        .map(|list| list.iter().filter_map(kv_from).collect())
        .unwrap_or_default()
}

fn parse_uuid(v: &Value) -> Option<Uuid> {
    v.as_str().and_then(|s| Uuid::parse_str(s).ok())
}

/// Scalar JSON value as a string; objects, arrays and null give "".
fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// Like `text`, but a missing or null value yields `default`.
fn text_or(v: Option<&Value>, default: &str) -> String {
    match v {
        None | Some(Value::Null) => default.to_string(),
        other => text(other),
    }
}

// ---------------------------------------------------------------------------
// Export helpers
// ---------------------------------------------------------------------------

fn export_kv(kv: &KeyValue) -> Value {
    json!({"key": kv.key, "value": kv.value, "disabled": !kv.enabled})
}

fn export_item(item: &Item) -> Value {
    match item {
        Item::Folder { id, name, items } => {
            let children: Vec<Value> = items.iter().map(export_item).collect();
            json!({"id": id.to_string(), "name": name, "item": children})
        }
        Item::Request(r) => json!({
            "id": r.id.to_string(),
            "name": r.name,
            "request": export_request(r),
        }),
    }
}

fn export_request(r: &Request) -> Value {
    let headers: Vec<Value> = r.headers.iter().map(export_kv).collect();
    let mut req = json!({
        "method": r.method.as_str(),
        "header": headers,
        "url": export_url(r),
        "auth": export_auth(&r.auth),
    });
    if let Some(body) = export_body(&r.body) {
        req["body"] = body;
    }
    req
}

/// `raw` holds only enabled parameters (as Postman does); `query` holds all of them so
/// disabled rows survive a round trip. A query already inline in `req.url` is moved into
/// the parameter list first (import would move it there anyway), so the effective URL is kept.
fn export_url(r: &Request) -> Value {
    let (base_part, inline_query) = split_query(&r.url);
    let base = base_part.to_string();
    let (protocol, rest) = match base.split_once("://") {
        Some((p, rest)) => (Some(p), rest),
        None => (None, base.as_str()),
    };
    let (host_part, path_part) = rest.split_once('/').unwrap_or((rest, ""));
    let host: Vec<&str> = host_part.split('.').filter(|h| !h.is_empty()).collect();
    let path: Vec<&str> = path_part.split('/').filter(|p| !p.is_empty()).collect();

    let mut rows = query_pairs(inline_query);
    rows.extend(r.params.iter().cloned());
    let query: Vec<Value> = rows.iter().map(export_kv).collect();

    let enabled: Vec<String> = rows
        .iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .map(|p| {
            format!(
                "{}={}",
                vars::encode_keep_placeholders(&p.key),
                vars::encode_keep_placeholders(&p.value)
            )
        })
        .collect();
    let mut raw = base.clone();
    if !enabled.is_empty() {
        raw.push(if raw.contains('?') { '&' } else { '?' });
        raw.push_str(&enabled.join("&"));
    }

    let mut url = json!({"raw": raw, "host": host, "path": path, "query": query});
    if let Some(p) = protocol {
        url["protocol"] = json!(p);
    }
    url
}

fn export_auth(a: &Auth) -> Value {
    match a {
        Auth::None => json!({"type": "noauth"}),
        Auth::Bearer { token } => json!({
            "type": "bearer",
            "bearer": [{"key": "token", "value": token, "type": "string"}],
        }),
        Auth::Basic { username, password } => json!({
            "type": "basic",
            "basic": [
                {"key": "username", "value": username, "type": "string"},
                {"key": "password", "value": password, "type": "string"},
            ],
        }),
        Auth::ApiKey {
            key,
            value,
            in_header,
        } => {
            let location = if *in_header { "header" } else { "query" };
            json!({
                "type": "apikey",
                "apikey": [
                    {"key": "key", "value": key, "type": "string"},
                    {"key": "value", "value": value, "type": "string"},
                    {"key": "in", "value": location, "type": "string"},
                ],
            })
        }
    }
}

fn export_body(b: &Body) -> Option<Value> {
    match b {
        Body::None => None,
        Body::Raw { language, text: body } => Some(json!({
            "mode": "raw",
            "raw": body,
            "options": {"raw": {"language": language_name(*language)}},
        })),
        Body::UrlEncoded(kvs) => {
            let rows: Vec<Value> = kvs.iter().map(export_kv).collect();
            Some(json!({"mode": "urlencoded", "urlencoded": rows}))
        }
        Body::FormData(kvs) => {
            let rows: Vec<Value> = kvs
                .iter()
                .map(|kv| json!({"key": kv.key, "value": kv.value, "disabled": !kv.enabled, "type": "text"}))
                .collect();
            Some(json!({"mode": "formdata", "formdata": rows}))
        }
    }
}

fn language_name(l: RawLanguage) -> &'static str {
    match l {
        RawLanguage::Json => "json",
        RawLanguage::Text => "text",
        RawLanguage::Xml => "xml",
        RawLanguage::Html => "html",
        RawLanguage::JavaScript => "javascript",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const V21_SAMPLE: &str = r#"{
      "info": {
        "_postman_id": "6f1d2c3a-1b2c-4d5e-8f90-a1b2c3d4e5f6",
        "name": "Shop API",
        "description": "ignored",
        "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
      },
      "auth": {"type": "bearer", "bearer": [{"key": "token", "value": "{{token}}", "type": "string"}]},
      "event": [],
      "variable": [
        {"key": "baseUrl", "value": "https://api.example.com"},
        {"key": "legacy", "value": "1", "disabled": true}
      ],
      "item": [
        {
          "name": "Users",
          "auth": {"type": "basic", "basic": [
            {"key": "username", "value": "admin", "type": "string"},
            {"key": "password", "value": "s3cret", "type": "string"}
          ]},
          "item": [
            {
              "id": "aaaaaaaa-0000-4000-8000-000000000001",
              "name": "List users",
              "request": {
                "method": "GET",
                "header": [
                  {"key": "Accept", "value": "application/json"},
                  {"key": "X-Debug", "value": "1", "disabled": true}
                ],
                "url": {
                  "raw": "https://api.example.com/v1/users?page=2&debug=1",
                  "protocol": "https",
                  "host": ["api", "example", "com"],
                  "path": ["v1", "users"],
                  "query": [
                    {"key": "page", "value": "2"},
                    {"key": "debug", "value": "1", "disabled": true}
                  ]
                }
              }
            },
            {
              "name": "Nested",
              "item": [
                {
                  "name": "Delete user",
                  "request": {
                    "method": "DELETE",
                    "url": "https://api.example.com/v1/users/7",
                    "auth": {"type": "noauth"}
                  }
                }
              ]
            }
          ]
        },
        {
          "name": "Create user",
          "request": {
            "method": "POST",
            "url": {"raw": "{{baseUrl}}/v1/users?dry=true", "host": ["{{baseUrl}}"], "path": ["v1", "users"]},
            "body": {"mode": "raw", "raw": "<user><name>Ada</name></user>", "options": {"raw": {"language": "xml"}}}
          }
        },
        {
          "name": "Login form",
          "request": {
            "method": "POST",
            "url": "{{baseUrl}}/login",
            "body": {"mode": "urlencoded", "urlencoded": [
              {"key": "user", "value": "ada"},
              {"key": "old", "value": "x", "disabled": true}
            ]},
            "auth": {"type": "apikey", "apikey": [
              {"key": "key", "value": "api_key"},
              {"key": "value", "value": "abc"},
              {"key": "in", "value": "query"}
            ]}
          }
        },
        {
          "name": "Upload",
          "request": {
            "method": "PUT",
            "url": "{{baseUrl}}/upload",
            "body": {"mode": "formdata", "formdata": [
              {"key": "title", "value": "Report", "type": "text"},
              {"key": "file", "type": "file", "src": "/tmp/a.png"},
              {"key": "draft", "value": "yes", "disabled": true}
            ]},
            "auth": {"type": "apikey", "apikey": [
              {"key": "key", "value": "X-Key"},
              {"key": "value", "value": "k1"},
              {"key": "in", "value": "header"}
            ]}
          }
        },
        {
          "name": "GraphQL",
          "request": {
            "method": "POST",
            "url": "{{baseUrl}}/graphql",
            "body": {"mode": "graphql", "graphql": {
              "query": "query($id: ID!) { user(id: $id) { name } }",
              "variables": "{\"id\": \"5\"}"
            }},
            "auth": {"type": "inherit"}
          }
        }
      ]
    }"#;

    const V20_SAMPLE: &str = r#"{
      "info": {
        "_postman_id": "0a0b0c0d-1111-4222-8333-444455556666",
        "name": "Legacy API",
        "schema": "https://schema.getpostman.com/json/collection/v2.0.0/collection.json"
      },
      "auth": {"type": "apikey", "apikey": {"key": "X-Token", "value": "c0ffee", "in": "header"}},
      "item": [
        {
          "name": "Login",
          "request": {
            "method": "POST",
            "header": [{"key": "Content-Type", "value": "application/json"}],
            "body": {"mode": "raw", "raw": "{\"user\":\"a\"}"},
            "url": "https://legacy.example.com/login?lang=de",
            "auth": {"type": "basic", "basic": {"username": "alice", "password": "pw"}}
          }
        },
        {
          "name": "Me",
          "request": {
            "method": "GET",
            "url": {"raw": "https://legacy.example.com/me", "host": ["legacy", "example", "com"], "path": ["me"]},
            "auth": {"type": "bearer", "bearer": {"token": "tok"}}
          }
        },
        {
          "name": "Query key",
          "request": {
            "method": "GET",
            "url": "https://legacy.example.com/k",
            "auth": {"type": "apikey", "apikey": {"key": "api_key", "value": "v", "in": "query"}}
          }
        },
        {"name": "Bare", "request": "https://legacy.example.com/bare"}
      ]
    }"#;

    fn request_of(item: &Item) -> &Request {
        match item {
            Item::Request(r) => r,
            Item::Folder { name, .. } => panic!("expected a request, found folder {name}"),
        }
    }

    fn disabled(key: &str, value: &str) -> KeyValue {
        KeyValue {
            enabled: false,
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn imports_v21_sample_with_all_features() {
        let c = import_collection(V21_SAMPLE).unwrap();
        assert_eq!(
            c.id,
            Uuid::parse_str("6f1d2c3a-1b2c-4d5e-8f90-a1b2c3d4e5f6").unwrap()
        );
        assert_eq!(c.name, "Shop API");
        assert_eq!(
            c.variables,
            vec![
                KeyValue::new("baseUrl", "https://api.example.com"),
                disabled("legacy", "1")
            ]
        );
        assert_eq!(c.items.len(), 5);

        let Item::Folder { name, items, .. } = &c.items[0] else {
            panic!("expected folder")
        };
        assert_eq!(name, "Users");
        assert_eq!(items.len(), 2);

        // Folder basic auth is inherited; URL comes from url.raw without its query.
        let list = request_of(&items[0]);
        assert_eq!(
            list.id,
            Uuid::parse_str("aaaaaaaa-0000-4000-8000-000000000001").unwrap()
        );
        assert_eq!(list.url, "https://api.example.com/v1/users");
        assert_eq!(
            list.params,
            vec![KeyValue::new("page", "2"), disabled("debug", "1")]
        );
        assert_eq!(
            list.headers,
            vec![
                KeyValue::new("Accept", "application/json"),
                disabled("X-Debug", "1")
            ]
        );
        assert_eq!(
            list.auth,
            Auth::Basic {
                username: "admin".into(),
                password: "s3cret".into()
            }
        );
        assert_eq!(list.method, Method::Get);

        // Nested folder; explicit noauth overrides the inherited basic auth.
        let Item::Folder { items: nested, .. } = &items[1] else {
            panic!("expected nested folder")
        };
        let del = request_of(&nested[0]);
        assert_eq!(del.method, Method::Delete);
        assert_eq!(del.url, "https://api.example.com/v1/users/7");
        assert_eq!(del.auth, Auth::None);

        // No auth set: collection-level bearer is inherited. Query from url.raw.
        let create = request_of(&c.items[1]);
        assert_eq!(create.url, "{{baseUrl}}/v1/users");
        assert_eq!(create.params, vec![KeyValue::new("dry", "true")]);
        assert_eq!(
            create.auth,
            Auth::Bearer {
                token: "{{token}}".into()
            }
        );
        assert_eq!(
            create.body,
            Body::Raw {
                language: RawLanguage::Xml,
                text: "<user><name>Ada</name></user>".into()
            }
        );

        let login = request_of(&c.items[2]);
        assert_eq!(login.url, "{{baseUrl}}/login");
        assert_eq!(
            login.body,
            Body::UrlEncoded(vec![KeyValue::new("user", "ada"), disabled("old", "x")])
        );
        assert_eq!(
            login.auth,
            Auth::ApiKey {
                key: "api_key".into(),
                value: "abc".into(),
                in_header: false
            }
        );

        // File fields are skipped; disabled text fields are kept.
        let upload = request_of(&c.items[3]);
        assert_eq!(
            upload.body,
            Body::FormData(vec![KeyValue::new("title", "Report"), disabled("draft", "yes")])
        );
        assert_eq!(
            upload.auth,
            Auth::ApiKey {
                key: "X-Key".into(),
                value: "k1".into(),
                in_header: true
            }
        );

        // GraphQL becomes raw JSON; "inherit" falls back to the collection bearer.
        let gql = request_of(&c.items[4]);
        assert_eq!(gql.method, Method::Post);
        assert_eq!(
            gql.auth,
            Auth::Bearer {
                token: "{{token}}".into()
            }
        );
        let Body::Raw { language, text } = &gql.body else {
            panic!("graphql should be raw")
        };
        assert_eq!(*language, RawLanguage::Json);
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            parsed,
            json!({"query": "query($id: ID!) { user(id: $id) { name } }", "variables": {"id": "5"}})
        );
    }

    #[test]
    fn imports_v20_sample_with_object_auth_and_string_requests() {
        let c = import_collection(V20_SAMPLE).unwrap();
        assert_eq!(c.name, "Legacy API");
        assert!(c.variables.is_empty());
        assert_eq!(c.items.len(), 4);

        let login = request_of(&c.items[0]);
        assert_eq!(login.url, "https://legacy.example.com/login");
        assert_eq!(login.params, vec![KeyValue::new("lang", "de")]);
        assert_eq!(
            login.headers,
            vec![KeyValue::new("Content-Type", "application/json")]
        );
        assert_eq!(
            login.auth,
            Auth::Basic {
                username: "alice".into(),
                password: "pw".into()
            }
        );
        // Raw body without options.raw.language falls back to Text.
        assert_eq!(
            login.body,
            Body::Raw {
                language: RawLanguage::Text,
                text: "{\"user\":\"a\"}".into()
            }
        );

        assert_eq!(request_of(&c.items[1]).auth, Auth::Bearer { token: "tok".into() });

        let key = request_of(&c.items[2]);
        assert_eq!(
            key.auth,
            Auth::ApiKey {
                key: "api_key".into(),
                value: "v".into(),
                in_header: false
            }
        );

        // String-form request: GET, and it inherits the collection-level apikey header.
        let bare = request_of(&c.items[3]);
        assert_eq!(bare.method, Method::Get);
        assert_eq!(bare.url, "https://legacy.example.com/bare");
        assert_eq!(bare.body, Body::None);
        assert_eq!(
            bare.auth,
            Auth::ApiKey {
                key: "X-Token".into(),
                value: "c0ffee".into(),
                in_header: true
            }
        );
    }

    #[test]
    fn url_raw_is_preferred_over_parts_and_query_is_read_from_raw() {
        let json = r#"{"info":{"name":"u"},"item":[{"name":"r","request":{"method":"GET",
            "url":{"raw":"https://raw.example/a?x=1","host":["other","host"],"path":["zzz"]}}}]}"#;
        let c = import_collection(json).unwrap();
        let r = request_of(&c.items[0]);
        assert_eq!(r.url, "https://raw.example/a");
        assert_eq!(r.params, vec![KeyValue::new("x", "1")]);
    }

    #[test]
    fn url_is_built_from_parts_when_raw_is_missing() {
        let json = r#"{"info":{"name":"p"},"item":[{"name":"r","request":{"method":"POST",
            "url":{"protocol":"https","host":["api","x","io"],"port":"8443","path":["v1","items"],
                   "query":[{"key":"q","value":"a b"},{"key":"off","value":"1","disabled":true}]}}}]}"#;
        let c = import_collection(json).unwrap();
        let r = request_of(&c.items[0]);
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.url, "https://api.x.io:8443/v1/items");
        assert_eq!(r.params, vec![KeyValue::new("q", "a b"), disabled("off", "1")]);
    }

    #[test]
    fn inline_query_in_model_url_keeps_the_effective_url() {
        let r = Request {
            url: "https://x.test/a?x=1".into(),
            params: vec![KeyValue::new("y", "2")],
            ..Default::default()
        };
        let before = crate::http::build_url(&r).unwrap();
        let c = Collection {
            items: vec![Item::Request(r)],
            ..Collection::new("q")
        };
        let back = import_collection(&export_collection(&c)).unwrap();
        let after = crate::http::build_url(request_of(&back.items[0])).unwrap();
        assert_eq!(after, before);
        assert_eq!(after.as_str(), "https://x.test/a?x=1&y=2");
    }

    #[test]
    fn collection_auth_inheritance_and_explicit_none() {
        let json = r#"{"info":{"name":"auth"},
            "auth":{"type":"basic","basic":[{"key":"username","value":"root"},{"key":"password","value":"toor"}]},
            "item":[
              {"name":"folder","auth":{"type":"bearer","bearer":[{"key":"token","value":"f"}]},
               "item":[{"name":"inherits folder","request":{"method":"GET","url":"x"}}]},
              {"name":"explicit none","request":{"method":"GET","url":"y","auth":{"type":"noauth"}}},
              {"name":"inherits root","request":{"method":"GET","url":"z"}}
            ]}"#;
        let c = import_collection(json).unwrap();
        let Item::Folder { items, .. } = &c.items[0] else {
            panic!("expected folder")
        };
        assert_eq!(request_of(&items[0]).auth, Auth::Bearer { token: "f".into() });
        assert_eq!(request_of(&c.items[1]).auth, Auth::None);
        assert_eq!(
            request_of(&c.items[2]).auth,
            Auth::Basic {
                username: "root".into(),
                password: "toor".into()
            }
        );
    }

    #[test]
    fn apikey_defaults_to_header_and_query_location_is_honoured() {
        let json = r#"{"info":{"name":"k"},"item":[
            {"name":"h","request":{"method":"GET","url":"a","auth":{"type":"apikey","apikey":[{"key":"key","value":"K"},{"key":"value","value":"V"}]}}},
            {"name":"q","request":{"method":"GET","url":"b","auth":{"type":"apikey","apikey":[{"key":"key","value":"K"},{"key":"value","value":"V"},{"key":"in","value":"query"}]}}}
        ]}"#;
        let c = import_collection(json).unwrap();
        assert_eq!(
            request_of(&c.items[0]).auth,
            Auth::ApiKey {
                key: "K".into(),
                value: "V".into(),
                in_header: true
            }
        );
        assert_eq!(
            request_of(&c.items[1]).auth,
            Auth::ApiKey {
                key: "K".into(),
                value: "V".into(),
                in_header: false
            }
        );
    }

    #[test]
    fn rejects_non_collections_with_helpful_errors() {
        let env = r#"{"name":"Staging","values":[{"key":"a","value":"1"}]}"#;
        let err = import_collection(env).unwrap_err();
        assert!(err.starts_with("Not a Postman collection"), "{err}");
        let err = import_collection("[1,2,3]").unwrap_err();
        assert!(err.starts_with("Not a Postman collection"), "{err}");
        let err = import_collection("{not json").unwrap_err();
        assert!(err.starts_with("Invalid JSON"), "{err}");
    }

    #[test]
    fn tolerates_malformed_nodes_without_panicking() {
        let json = r#"{"info":{"name":5},"item":[5,null,{"name":"x","request":3},{"item":"bad"},
            {"name":"ok","request":{"method":"","url":{"raw":null},"header":"nope","body":{"mode":"file"}}}]}"#;
        let c = import_collection(json).unwrap();
        assert_eq!(c.name, "5");
        assert_eq!(c.items.len(), 1);
        let r = request_of(&c.items[0]);
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.url, "");
        assert!(r.headers.is_empty());
        assert_eq!(r.body, Body::None);
    }

    #[test]
    fn export_is_valid_v21_with_schema_and_ids() {
        let c = import_collection(V21_SAMPLE).unwrap();
        let out = export_collection(&c);
        let v: Value = serde_json::from_str(&out).expect("export must be valid JSON");
        assert_eq!(v["info"]["schema"], SCHEMA_V21);
        assert_eq!(v["info"]["_postman_id"], "6f1d2c3a-1b2c-4d5e-8f90-a1b2c3d4e5f6");
        assert_eq!(
            v["item"][0]["item"][0]["id"],
            "aaaaaaaa-0000-4000-8000-000000000001"
        );
        let url = &v["item"][0]["item"][0]["request"]["url"];
        assert_eq!(url["protocol"], "https");
        assert_eq!(url["raw"], "https://api.example.com/v1/users?page=2");
        assert_eq!(url["query"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn round_trip_of_imported_sample_is_identity() {
        for sample in [V21_SAMPLE, V20_SAMPLE] {
            let c = import_collection(sample).unwrap();
            let again = import_collection(&export_collection(&c)).unwrap();
            assert_eq!(again, c);
        }
    }

    #[test]
    fn round_trip_of_hand_built_collection_covers_every_model_variant() {
        let mut c = Collection::new("Round trip");
        c.variables = vec![KeyValue::new("host", "api.test"), disabled("old", "1")];

        let get = Request {
            name: "Get".into(),
            method: Method::Get,
            url: "https://{{host}}/items".into(),
            params: vec![KeyValue::new("q", "a"), disabled("skip", "1")],
            headers: vec![KeyValue::new("Accept", "*/*")],
            body: Body::None,
            auth: Auth::Bearer {
                token: "{{tok}}".into(),
            },
            ..Default::default()
        };
        let put = Request {
            name: "Raw".into(),
            method: Method::Put,
            url: "https://{{host}}/items/1".into(),
            params: vec![],
            headers: vec![disabled("X-Off", "1")],
            body: Body::Raw {
                language: RawLanguage::JavaScript,
                text: "console.log(1)".into(),
            },
            auth: Auth::Basic {
                username: "u".into(),
                password: "p".into(),
            },
            ..Default::default()
        };
        let form = Request {
            name: "Form".into(),
            method: Method::Post,
            url: "https://x.test/form".into(),
            body: Body::UrlEncoded(vec![KeyValue::new("a", "1"), disabled("b", "2")]),
            auth: Auth::ApiKey {
                key: "X-Api".into(),
                value: "v".into(),
                in_header: true,
            },
            ..Default::default()
        };
        let multipart = Request {
            name: "Multipart".into(),
            method: Method::Patch,
            url: "https://x.test/up".into(),
            body: Body::FormData(vec![KeyValue::new("title", "t")]),
            auth: Auth::ApiKey {
                key: "api_key".into(),
                value: "v".into(),
                in_header: false,
            },
            ..Default::default()
        };
        let none = Request {
            name: "Explicit none".into(),
            method: Method::Delete,
            url: "https://x.test/del".into(),
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"a\":1}".into(),
            },
            auth: Auth::None,
            ..Default::default()
        };
        let plain = Request {
            name: "Head".into(),
            method: Method::Head,
            url: "https://x.test/h".into(),
            params: vec![KeyValue::new("only", "param")],
            ..Default::default()
        };
        let options = Request {
            name: "Options".into(),
            method: Method::Options,
            url: "".into(),
            params: vec![KeyValue::new("k", "v")],
            body: Body::Raw {
                language: RawLanguage::Html,
                text: "<p>x</p>".into(),
            },
            ..Default::default()
        };
        let xml = Request {
            name: "Xml".into(),
            method: Method::Post,
            url: "https://x.test/xml".into(),
            body: Body::Raw {
                language: RawLanguage::Xml,
                text: "<a/>".into(),
            },
            ..Default::default()
        };
        let text_body = Request {
            name: "Text".into(),
            method: Method::Post,
            url: "https://x.test/text".into(),
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "plain".into(),
            },
            ..Default::default()
        };

        c.items = vec![
            Item::Request(get),
            Item::Request(put),
            Item::Folder {
                id: Uuid::new_v4(),
                name: "Folder".into(),
                items: vec![
                    Item::Request(form),
                    Item::Folder {
                        id: Uuid::new_v4(),
                        name: "Empty".into(),
                        items: vec![],
                    },
                ],
            },
            Item::Request(multipart),
            Item::Request(none),
            Item::Request(plain),
            Item::Request(options),
            Item::Request(xml),
            Item::Request(text_body),
        ];

        let exported = export_collection(&c);
        let back = import_collection(&exported).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn graphql_export_round_trips_as_raw_json() {
        let json = r#"{"info":{"name":"g"},"item":[{"name":"q","request":{"method":"POST","url":"u",
            "body":{"mode":"graphql","graphql":{"query":"{ a }","variables":""}}}}]}"#;
        let c = import_collection(json).unwrap();
        let back = import_collection(&export_collection(&c)).unwrap();
        assert_eq!(back, c);
        let Body::Raw { language, text } = &request_of(&back.items[0]).body else {
            panic!("raw")
        };
        assert_eq!(*language, RawLanguage::Json);
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            json!({"query": "{ a }", "variables": {}})
        );
    }

    #[test]
    fn environment_round_trip_and_flags() {
        let json = r#"{"id":"0c0c0c0c-0000-4000-8000-00000000000e","name":"Staging","values":[
            {"key":"host","value":"stg.example.com","enabled":true,"type":"default"},
            {"key":"token","value":"t","enabled":false,"type":"secret"}],
            "_postman_variable_scope":"environment"}"#;
        let e = import_environment(json).unwrap();
        assert_eq!(e.name, "Staging");
        assert_eq!(
            e.id,
            Uuid::parse_str("0c0c0c0c-0000-4000-8000-00000000000e").unwrap()
        );
        assert_eq!(
            e.variables,
            vec![KeyValue::new("host", "stg.example.com"), disabled("token", "t")]
        );

        let exported = export_environment(&e);
        let v: Value = serde_json::from_str(&exported).unwrap();
        assert_eq!(v["values"][1]["enabled"], false);
        assert_eq!(import_environment(&exported).unwrap(), e);
    }

    #[test]
    fn environment_import_rejects_non_environments() {
        let err = import_environment(V21_SAMPLE).unwrap_err();
        assert!(err.starts_with("Not a Postman environment"), "{err}");
        assert!(import_environment("nope").is_err());
    }

    #[test]
    fn language_names_are_case_insensitive() {
        assert_eq!(parse_language("JavaScript"), RawLanguage::JavaScript);
        assert_eq!(parse_language("HTML"), RawLanguage::Html);
        assert_eq!(parse_language("weird"), RawLanguage::Text);
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    use crate::http;

    #[test]
    fn raw_query_is_decoded_once() {
        let json = r#"{"info":{"name":"c"},"item":[{"name":"r","request":{"method":"GET","url":{"raw":"https://x.test/s?q=a%20b&tag=a%26b"}}}]}"#;
        let c = import_collection(json).unwrap();
        let Item::Request(req) = &c.items[0] else {
            panic!("expected request")
        };
        assert_eq!(req.params[0].value, "a b");
        assert_eq!(req.params[1].value, "a&b");
        assert_eq!(
            http::build_url(req).unwrap().as_str(),
            "https://x.test/s?q=a+b&tag=a%26b"
        );
    }

    #[test]
    fn unsupported_method_is_an_import_error() {
        let json = r#"{"info":{"name":"c"},"item":[{"name":"r","request":{"method":"CONNECT","url":"https://x.test/"}}]}"#;
        let err = import_collection(json).unwrap_err();
        assert!(err.contains("CONNECT"), "{err}");
    }

    #[test]
    fn export_raw_encodes_reserved_characters() {
        let mut req = Request {
            url: "https://x.test/s".into(),
            ..Default::default()
        };
        req.params = vec![KeyValue::new("tag", "a&b"), KeyValue::new("x", "1 2")];
        let c = Collection {
            id: Uuid::new_v4(),
            name: "c".into(),
            items: vec![Item::Request(req)],
            variables: vec![],
        };
        let exported: Value = serde_json::from_str(&export_collection(&c)).unwrap();
        assert_eq!(
            exported["item"][0]["request"]["url"]["raw"],
            "https://x.test/s?tag=a%26b&x=1+2"
        );
        let back = import_collection(&export_collection(&c)).unwrap();
        let Item::Request(r) = &back.items[0] else {
            panic!()
        };
        assert_eq!(r.params[0].value, "a&b");
        assert_eq!(r.params[1].value, "1 2");
    }
}
