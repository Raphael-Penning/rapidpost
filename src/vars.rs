//! `{{variable}}` substitution. Layers are given highest-precedence first,
//! e.g. `[environment, collection, globals]`.

use crate::model::{Auth, Body, KeyValue, Request};

fn lookup<'a>(name: &str, layers: &[&'a [KeyValue]]) -> Option<&'a str> {
    layers.iter().find_map(|layer| {
        layer.iter().find(|kv| kv.enabled && kv.key == name).map(|kv| kv.value.as_str())
    })
}

/// Replace every `{{name}}` with its value. Unknown variables are left untouched.
/// Substitution is single-pass (values are not re-expanded).
pub fn resolve(input: &str, layers: &[&[KeyValue]]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let name = after[..end].trim();
                match lookup(name, layers) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Names of `{{vars}}` in `input` that no layer defines.
pub fn unresolved(input: &str, layers: &[&[KeyValue]]) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let name = after[..end].trim().to_string();
        if lookup(&name, layers).is_none() && !found.contains(&name) {
            found.push(name);
        }
        rest = &after[end + 2..];
    }
    found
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
            Body::Raw { language, text } => Body::Raw { language: *language, text: r(text) },
            Body::UrlEncoded(kvs) => Body::UrlEncoded(resolve_kvs(kvs, layers)),
            Body::FormData(kvs) => Body::FormData(resolve_kvs(kvs, layers)),
        },
        auth: match &req.auth {
            Auth::None => Auth::None,
            Auth::Bearer { token } => Auth::Bearer { token: r(token) },
            Auth::Basic { username, password } => {
                Auth::Basic { username: r(username), password: r(password) }
            }
            Auth::ApiKey { key, value, in_header } => {
                Auth::ApiKey { key: r(key), value: r(value), in_header: *in_header }
            }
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
        assert_eq!(resolve("https://{{host}}/v{{ v }}/{{x}}", layers), "https://env.example/v1/{{x}}");
        assert_eq!(unresolved("{{x}} {{host}} {{x}}", layers), vec!["x".to_string()]);
        assert_eq!(resolve("a {{ b", layers), "a {{ b");
    }

    #[test]
    fn disabled_vars_skipped() {
        let mut env = vec![KeyValue::new("a", "1")];
        env[0].enabled = false;
        assert_eq!(resolve("{{a}}", &[&env]), "{{a}}");
    }
}
