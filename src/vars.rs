//! `{{variable}}` substitution. Layers are given highest-precedence first,
//! e.g. `[environment, collection, globals]`.

use crate::model::{Auth, Body, KeyValue, Request};

fn lookup<'a>(name: &str, layers: &[&'a [KeyValue]]) -> Option<&'a str> {
    layers.iter().find_map(|layer| {
        layer
            .iter()
            .find(|kv| kv.enabled && kv.key == name)
            .map(|kv| kv.value.as_str())
    })
}

/// Next `{{name}}` placeholder in `s` as (start, end, trimmed name). A `{{` that is followed
/// by another `{{` before any `}}` is a literal, so the valid placeholder after it is still found.
fn next_placeholder(s: &str) -> Option<(usize, usize, &str)> {
    let mut from = 0;
    loop {
        let start = from + s[from..].find("{{")?;
        let after = start + 2;
        let end = after + s[after..].find("}}")?;
        let name = &s[after..end];
        match name.find("{{") {
            Some(inner) => from = after + inner,
            None => return Some((start, end + 2, name.trim())),
        }
    }
}

/// Replace every `{{name}}` with its value. Unknown variables are left untouched.
/// Substitution is single-pass (values are not re-expanded).
pub fn resolve(input: &str, layers: &[&[KeyValue]]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some((start, end, name)) = next_placeholder(&input[pos..]) {
        out.push_str(&input[pos..pos + start]);
        match lookup(name, layers) {
            Some(v) => out.push_str(v),
            None => out.push_str(&input[pos + start..pos + end]),
        }
        pos += end;
    }
    out.push_str(&input[pos..]);
    out
}

/// Names of `{{vars}}` in `input` that no layer defines.
pub fn unresolved(input: &str, layers: &[&[KeyValue]]) -> Vec<String> {
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some((_, end, name)) = next_placeholder(&input[pos..]) {
        let name = name.to_string();
        if lookup(&name, layers).is_none() && !found.contains(&name) {
            found.push(name);
        }
        pos += end;
    }
    found
}

/// Percent-encodes `s` as a query component, but copies `{{...}}` placeholders unchanged so
/// that variable names keep their spaces and braces readable.
pub fn encode_keep_placeholders(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some((start, end, _)) = next_placeholder(&s[pos..]) {
        out.push_str(&form_encode(&s[pos..pos + start]));
        out.push_str(&s[pos + start..pos + end]);
        pos += end;
    }
    out.push_str(&form_encode(&s[pos..]));
    out
}

fn form_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn resolve_kvs(kvs: &[KeyValue], layers: &[&[KeyValue]]) -> Vec<KeyValue> {
    kvs.iter()
        .map(|kv| KeyValue {
            enabled: kv.enabled,
            key: resolve(&kv.key, layers),
            value: resolve(&kv.value, layers),
        })
        .collect()
}

/// Returns a copy of `req` with every string field resolved.
pub fn resolve_request(req: &Request, layers: &[&[KeyValue]]) -> Request {
    let r = |s: &str| resolve(s, layers);
    Request {
        id: req.id,
        name: req.name.clone(),
        method: req.method,
        url: r(&req.url),
        params: resolve_kvs(&req.params, layers),
        headers: resolve_kvs(&req.headers, layers),
        body: match &req.body {
            Body::None => Body::None,
            Body::Raw { language, text } => Body::Raw {
                language: *language,
                text: r(text),
            },
            Body::UrlEncoded(kvs) => Body::UrlEncoded(resolve_kvs(kvs, layers)),
            Body::FormData(kvs) => Body::FormData(resolve_kvs(kvs, layers)),
        },
        auth: match &req.auth {
            Auth::None => Auth::None,
            Auth::Bearer { token } => Auth::Bearer { token: r(token) },
            Auth::Basic { username, password } => Auth::Basic {
                username: r(username),
                password: r(password),
            },
            Auth::ApiKey {
                key,
                value,
                in_header,
            } => Auth::ApiKey {
                key: r(key),
                value: r(value),
                in_header: *in_header,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_and_unknown() {
        let env = vec![KeyValue::new("host", "env.example")];
        let glob = vec![KeyValue::new("host", "glob.example"), KeyValue::new("v", "1")];
        let layers: &[&[KeyValue]] = &[&env, &glob];
        assert_eq!(
            resolve("https://{{host}}/v{{ v }}/{{x}}", layers),
            "https://env.example/v1/{{x}}"
        );
        assert_eq!(unresolved("{{x}} {{host}} {{x}}", layers), vec!["x".to_string()]);
        assert_eq!(resolve("a {{ b", layers), "a {{ b");
    }

    #[test]
    fn unmatched_open_does_not_swallow_valid_placeholder() {
        let env = vec![KeyValue::new("host", "env.example")];
        let layers: &[&[KeyValue]] = &[&env];
        assert_eq!(resolve("{{ {{host}}/x", layers), "{{ env.example/x");
        assert_eq!(unresolved("{{ {{nope}}", layers), vec!["nope".to_string()]);
    }

    #[test]
    fn encode_keeps_placeholders() {
        assert_eq!(encode_keep_placeholders("{{ base }}"), "{{ base }}");
        assert_eq!(encode_keep_placeholders("a b&{{ x y }}"), "a+b%26{{ x y }}");
    }

    #[test]
    fn disabled_vars_skipped() {
        let mut env = vec![KeyValue::new("a", "1")];
        env[0].enabled = false;
        assert_eq!(resolve("{{a}}", &[&env]), "{{a}}");
    }
}
