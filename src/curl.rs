//! cURL command import/export.
//!
//! `parse_curl` accepts bash (`\` continuations, `$'...'` ANSI-C strings) and Windows cmd
//! (`^` escapes, as copied by Chrome on Windows) commands. `to_curl` emits bash syntax that
//! `parse_curl` reads back into an equivalent request.
use base64::Engine as _;
use url::form_urlencoded;

use crate::http;
use crate::model::{Auth, Body, KeyValue, Method, RawLanguage, Request};

/// Parse a `curl ...` command line (as copied from browser devtools) into a Request.
pub fn parse_curl(cmd: &str) -> Result<Request, String> {
    let normalized = normalize(cmd);
    let args = shell_words::split(&normalized).map_err(|e| format!("Could not parse command: {e}"))?;
    let first = args.first().ok_or("Empty command")?;
    let program = first
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if program != "curl" && program != "curl.exe" {
        return Err("Command does not start with curl".into());
    }

    let mut st = State::default();
    let mut positional: Vec<String> = Vec::new();
    let mut end_of_opts = false;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].clone();
        i += 1;
        if end_of_opts || !a.starts_with('-') || a == "-" {
            positional.push(a);
            continue;
        }
        if a == "--" {
            end_of_opts = true;
            continue;
        }
        if let Some(name) = a.strip_prefix("--") {
            let (name, inline) = match name.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (name, None),
            };
            if takes_value(name) {
                let value = match inline {
                    Some(v) => v,
                    None => {
                        let v = args
                            .get(i)
                            .cloned()
                            .ok_or_else(|| format!("--{name} needs a value"))?;
                        i += 1;
                        v
                    }
                };
                st.apply(name, Some(value))?;
            } else {
                st.apply(name, None)?;
            }
        } else {
            let chars: Vec<char> = a[1..].chars().collect();
            let mut j = 0;
            while j < chars.len() {
                let c = chars[j];
                j += 1;
                let Some(long) = short_to_long(c) else { continue };
                if takes_value(long) {
                    let rest: String = chars[j..].iter().collect();
                    let value = if rest.is_empty() {
                        let v = args
                            .get(i)
                            .cloned()
                            .ok_or_else(|| format!("-{c} needs a value"))?;
                        i += 1;
                        v
                    } else {
                        rest
                    };
                    st.apply(long, Some(value))?;
                    break;
                }
                st.apply(long, None)?;
            }
        }
    }
    st.into_request(&positional)
}

/// Render a Request as a single-line-per-flag bash cURL command.
pub fn to_curl(req: &Request) -> String {
    let url = match http::build_url(req) {
        Ok(u) => u.to_string(),
        Err(_) => req.url.clone(),
    };
    let mut lines = vec![format!(
        "curl --location --request {} {}",
        req.method.as_str(),
        sh_quote(&url)
    )];
    for (k, v) in http::effective_headers(req) {
        lines.push(format!("--header {}", sh_quote(&format!("{k}: {v}"))));
    }
    match &req.body {
        Body::None => {}
        Body::Raw { text, .. } => lines.push(format!("--data-raw {}", sh_quote(text))),
        Body::UrlEncoded(kvs) => {
            let pairs = enabled_pairs(kvs);
            if !pairs.is_empty() {
                lines.push(format!("--data-raw {}", sh_quote(&encode_pairs(&pairs))));
            }
        }
        Body::FormData(kvs) => {
            for (k, v) in enabled_pairs(kvs) {
                // curl treats a leading @ or < as a file reference; --form-string keeps it literal.
                let flag = if v.starts_with('@') || v.starts_with('<') {
                    "--form-string"
                } else {
                    "--form"
                };
                lines.push(format!("{flag} {}", sh_quote(&format!("{k}={v}"))));
            }
        }
    }
    lines.join(" \\\n  ")
}

// ---------------------------------------------------------------------------
// Helpers shared with codegen
// ---------------------------------------------------------------------------

/// Single-quote a string for POSIX shells.
pub(crate) fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub(crate) fn enabled_pairs(kvs: &[KeyValue]) -> Vec<(&str, &str)> {
    kvs.iter()
        .filter(|kv| kv.enabled)
        .map(|kv| (kv.key.as_str(), kv.value.as_str()))
        .collect()
}

/// `application/x-www-form-urlencoded` serialization of key/value pairs.
pub(crate) fn encode_pairs(pairs: &[(&str, &str)]) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}

// ---------------------------------------------------------------------------
// Normalization: prompts, cmd carets, line continuations, $'...' strings
// ---------------------------------------------------------------------------

fn normalize(cmd: &str) -> String {
    let mut text = cmd.trim();
    if let Some(rest) = text.strip_prefix("$ ") {
        text = rest.trim_start();
    }
    let cmd_mode = is_cmd_mode(text);
    let chars: Vec<char> = if cmd_mode {
        unescape_cmd(text)
    } else {
        text.chars().collect()
    };
    bash_pass(&chars)
}

/// Decides whether the command is Windows cmd style (`^` escapes). Cmd mode is on when the
/// first argument starts with `^"` (how cmd exports quote the URL), or when a `^` followed by
/// `"` or a line break appears outside bash single quotes. Quoted bodies such as `'a^"b'`
/// therefore never switch the whole command to cmd mode.
fn is_cmd_mode(text: &str) -> bool {
    if text
        .split_whitespace()
        .nth(1)
        .is_some_and(|arg| arg.starts_with("^\""))
    {
        return true;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut in_single = false;
    let mut ansi = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_single {
            if ansi && c == '\\' {
                i += 2;
                continue;
            }
            if c == '\'' {
                in_single = false;
            }
        } else if c == '\'' {
            in_single = true;
            ansi = i > 0 && chars[i - 1] == '$';
        } else if c == '^' && matches!(chars.get(i + 1), Some('"' | '\n' | '\r')) {
            return true;
        }
        i += 1;
    }
    false
}

/// Windows cmd: `^` escapes the next character; `^` at end of line continues the command.
fn unescape_cmd(text: &str) -> Vec<char> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == '^' {
            if i + 1 < s.len() && s[i + 1] == '\r' && i + 2 < s.len() && s[i + 2] == '\n' {
                out.push(' ');
                i += 3;
                continue;
            }
            if i + 1 < s.len() && s[i + 1] == '\n' {
                out.push(' ');
                i += 2;
                continue;
            }
            if i + 1 < s.len() {
                out.push(s[i + 1]);
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// Bash pass: removes `\`-newline continuations and rewrites `$'...'` as plain single quotes
/// so that `shell_words::split` can handle the result.
fn bash_pass(s: &[char]) -> String {
    #[derive(PartialEq, Clone, Copy)]
    enum Q {
        None,
        Single,
        Double,
    }
    let n = s.len();
    let mut out = String::with_capacity(n);
    let mut q = Q::None;
    let mut i = 0;
    while i < n {
        let c = s[i];
        match q {
            Q::Single => {
                if c == '\'' {
                    q = Q::None;
                }
                out.push(c);
                i += 1;
            }
            Q::Double => {
                if c == '"' {
                    q = Q::None;
                    out.push(c);
                    i += 1;
                } else if c == '\\' && i + 1 < n && s[i + 1] == '\n' {
                    i += 2;
                } else if c == '\\' && i + 1 < n {
                    out.push(c);
                    out.push(s[i + 1]);
                    i += 2;
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            Q::None => {
                if c == '$' && i + 1 < n && s[i + 1] == '\'' {
                    let (decoded, next) = decode_ansi(s, i + 2);
                    out.push('\'');
                    for ch in decoded.chars() {
                        if ch == '\'' {
                            out.push_str("'\\''");
                        } else {
                            out.push(ch);
                        }
                    }
                    out.push('\'');
                    i = next;
                } else if c == '\\' {
                    let mut j = i + 1;
                    while j < n && matches!(s[j], ' ' | '\t' | '\r') {
                        j += 1;
                    }
                    if j < n && s[j] == '\n' {
                        out.push(' ');
                        i = j + 1;
                    } else if i + 1 < n {
                        out.push(c);
                        out.push(s[i + 1]);
                        i += 2;
                    } else {
                        out.push(c);
                        i += 1;
                    }
                } else {
                    match c {
                        '\'' => q = Q::Single,
                        '"' => q = Q::Double,
                        _ => {}
                    }
                    out.push(c);
                    i += 1;
                }
            }
        }
    }
    out
}

fn read_radix(s: &[char], i: usize, radix: u32, max: usize) -> (Option<char>, usize) {
    let mut v: u32 = 0;
    let mut n = 0;
    while n < max && i + n < s.len() {
        match s[i + n].to_digit(radix) {
            Some(d) => {
                v = v.wrapping_mul(radix).wrapping_add(d);
                n += 1;
            }
            None => break,
        }
    }
    if n == 0 {
        (None, 0)
    } else {
        (char::from_u32(v), n)
    }
}

/// Decodes the body of a bash `$'...'` string starting at `i`. Returns the text and the index
/// just after the closing quote.
fn decode_ansi(s: &[char], mut i: usize) -> (String, usize) {
    let mut out = String::new();
    while i < s.len() {
        let c = s[i];
        if c == '\'' {
            return (out, i + 1);
        }
        if c != '\\' || i + 1 >= s.len() {
            out.push(c);
            i += 1;
            continue;
        }
        let e = s[i + 1];
        i += 2;
        let simple = match e {
            'n' => Some('\n'),
            't' => Some('\t'),
            'r' => Some('\r'),
            '\\' => Some('\\'),
            '\'' => Some('\''),
            '"' => Some('"'),
            '?' => Some('?'),
            'a' => Some('\u{7}'),
            'b' => Some('\u{8}'),
            'e' | 'E' => Some('\u{1b}'),
            'f' => Some('\u{c}'),
            'v' => Some('\u{b}'),
            _ => None,
        };
        if let Some(ch) = simple {
            out.push(ch);
            continue;
        }
        match e {
            'x' => match read_radix(s, i, 16, 2) {
                (Some(ch), n) => {
                    out.push(ch);
                    i += n;
                }
                (None, _) => out.push_str("\\x"),
            },
            'u' | 'U' => {
                let max = if e == 'u' { 4 } else { 8 };
                match read_radix(s, i, 16, max) {
                    (Some(ch), n) => {
                        out.push(ch);
                        i += n;
                    }
                    (None, _) => {
                        out.push('\\');
                        out.push(e);
                    }
                }
            }
            '0'..='7' => {
                let mut val = e.to_digit(8).unwrap_or(0);
                let mut n = 0;
                while n < 2 && i + n < s.len() && s[i + n].is_digit(8) {
                    val = val * 8 + s[i + n].to_digit(8).unwrap_or(0);
                    n += 1;
                }
                i += n;
                if let Some(ch) = char::from_u32(val) {
                    out.push(ch);
                }
            }
            _ => {
                out.push('\\');
                out.push(e);
            }
        }
    }
    (out, i)
}

// ---------------------------------------------------------------------------
// Flag table
// ---------------------------------------------------------------------------

fn short_to_long(c: char) -> Option<&'static str> {
    Some(match c {
        'X' => "request",
        'H' => "header",
        'd' => "data",
        'F' => "form",
        'u' => "user",
        'G' => "get",
        'I' => "head",
        'A' => "user-agent",
        'b' => "cookie",
        'e' => "referer",
        'o' => "output",
        'm' => "max-time",
        'x' => "proxy",
        'U' => "proxy-user",
        'c' => "cookie-jar",
        'r' => "range",
        'T' => "upload-file",
        'E' => "cert",
        'K' => "config",
        'C' => "continue-at",
        'w' => "write-out",
        'y' => "speed-time",
        'Y' => "speed-limit",
        'z' => "time-cond",
        'Q' => "quote",
        't' => "telnet-option",
        'k' => "insecure",
        'L' => "location",
        's' => "silent",
        'S' => "show-error",
        'v' => "verbose",
        'i' => "include",
        'f' => "fail",
        'O' => "remote-name",
        'n' => "netrc",
        'g' => "globoff",
        'N' => "no-buffer",
        'j' => "junk-session-cookies",
        'J' => "remote-header-name",
        'R' => "remote-time",
        'p' => "proxytunnel",
        'l' => "list-only",
        'q' => "disable",
        '4' => "ipv4",
        '6' => "ipv6",
        _ => return None,
    })
}

/// Long options that consume the following value (ignored ones included, so their value is
/// never mistaken for the URL).
fn takes_value(long: &str) -> bool {
    matches!(
        long,
        "request"
            | "header"
            | "data"
            | "data-ascii"
            | "data-binary"
            | "data-raw"
            | "data-urlencode"
            | "json"
            | "form"
            | "form-string"
            | "user"
            | "cookie"
            | "user-agent"
            | "referer"
            | "url"
            | "connect-to"
            | "doh-url"
            | "url-query"
            | "ftp-port"
            | "ftp-account"
            | "ftp-alternative-to-user"
            | "ftp-method"
            | "ftp-ssl-ccc-mode"
            | "hostpubmd5"
            | "login-options"
            | "local-port"
            | "keepalive-time"
            | "variable"
            | "mail-from"
            | "mail-rcpt"
            | "mail-auth"
            | "tls-max"
            | "tlsuser"
            | "tlspassword"
            | "tlsauthtype"
            | "socks4a"
            | "socks5-hostname"
            | "preproxy"
            | "oauth2-bearer"
            | "output"
            | "write-out"
            | "max-time"
            | "connect-timeout"
            | "proxy"
            | "proxy-user"
            | "proxy-header"
            | "cookie-jar"
            | "range"
            | "upload-file"
            | "cert"
            | "key"
            | "cacert"
            | "capath"
            | "resolve"
            | "retry"
            | "retry-delay"
            | "retry-max-time"
            | "limit-rate"
            | "max-redirs"
            | "max-filesize"
            | "interface"
            | "config"
            | "expect100-timeout"
            | "continue-at"
            | "ciphers"
            | "pinnedpubkey"
            | "aws-sigv4"
            | "time-cond"
            | "dns-servers"
            | "engine"
            | "speed-time"
            | "speed-limit"
            | "quote"
            | "telnet-option"
            | "netrc-file"
            | "trace"
            | "trace-ascii"
            | "unix-socket"
            | "socks5"
            | "socks4"
            | "stderr"
    )
}

#[derive(Default)]
struct State {
    url: Option<String>,
    method: Option<Method>,
    head: bool,
    get: bool,
    headers: Vec<KeyValue>,
    cookies: Vec<String>,
    data: Vec<String>,
    url_encoded: bool,
    json: bool,
    form: Vec<KeyValue>,
    user: Option<(String, String)>,
}

impl State {
    fn apply(&mut self, long: &str, value: Option<String>) -> Result<(), String> {
        let v = value.unwrap_or_default();
        match long {
            "request" => {
                self.method = Some(Method::parse(&v).ok_or_else(|| format!("Unsupported HTTP method: {v}"))?);
            }
            "head" => self.head = true,
            "get" => self.get = true,
            "url" => self.url = Some(v),
            "header" => {
                if let Some(kv) = parse_header(&v) {
                    self.headers.push(kv);
                }
            }
            "referer" => self.headers.push(KeyValue::new("Referer", v)),
            "user-agent" => self.headers.push(KeyValue::new("User-Agent", v)),
            "cookie" => self.cookies.push(v),
            "oauth2-bearer" => self
                .headers
                .push(KeyValue::new("Authorization", format!("Bearer {v}"))),
            "data" | "data-ascii" | "data-binary" | "data-raw" => self.data.push(v),
            "json" => {
                self.json = true;
                self.data.push(v);
            }
            "data-urlencode" => {
                self.url_encoded = true;
                self.data.push(encode_urlencode_item(&v));
            }
            "form" | "form-string" => self.form.push(parse_form_field(&v)),
            "user" => {
                let user = match v.split_once(':') {
                    Some((u, p)) => (u.to_string(), p.to_string()),
                    None => (v.clone(), String::new()),
                };
                self.user = Some(user);
            }
            _ => {}
        }
        Ok(())
    }

    fn into_request(self, positional: &[String]) -> Result<Request, String> {
        let raw_url = self
            .url
            .clone()
            .or_else(|| pick_url(positional))
            .ok_or("No URL found in command")?;
        let without_fragment = raw_url.trim().split('#').next().unwrap_or("").to_string();
        let (base, query) = match without_fragment.split_once('?') {
            Some((b, q)) => (b.to_string(), Some(q.to_string())),
            None => (without_fragment, None),
        };
        if base.is_empty() {
            return Err("No URL found in command".into());
        }
        let mut params: Vec<KeyValue> = query
            .map(|q| {
                form_urlencoded::parse(q.as_bytes())
                    .map(|(k, v)| KeyValue::new(k, v))
                    .collect()
            })
            .unwrap_or_default();

        let mut headers = self.headers.clone();
        if !self.cookies.is_empty() {
            headers.push(KeyValue::new("Cookie", self.cookies.join("; ")));
        }
        if self.json {
            add_header_if_missing(&mut headers, "Content-Type", "application/json");
            add_header_if_missing(&mut headers, "Accept", "application/json");
        }

        let mut auth = Auth::None;
        if let Some((username, password)) = self.user.clone() {
            auth = Auth::Basic { username, password };
        } else if let Some(idx) = headers
            .iter()
            .position(|h| h.key.eq_ignore_ascii_case("authorization"))
        {
            let value = headers[idx].value.trim().to_string();
            if let Some(token) = strip_prefix_ci(&value, "bearer ") {
                auth = Auth::Bearer {
                    token: token.trim().to_string(),
                };
                headers.remove(idx);
            } else if let Some(creds) = strip_prefix_ci(&value, "basic ").and_then(|e| decode_basic(e.trim()))
            {
                auth = Auth::Basic {
                    username: creds.0,
                    password: creds.1,
                };
                headers.remove(idx);
            }
        }

        let has_form = !self.form.is_empty();
        let mut data_text = if self.data.is_empty() {
            None
        } else {
            Some(self.data.join("&"))
        };
        if self.get {
            if let Some(d) = data_text.take() {
                params.extend(form_urlencoded::parse(d.as_bytes()).map(|(k, v)| KeyValue::new(k, v)));
            }
        }

        let method = self.method.unwrap_or(if self.head {
            Method::Head
        } else if (data_text.is_some() || has_form) && !self.get {
            Method::Post
        } else {
            Method::Get
        });

        let body = if has_form {
            Body::FormData(self.form.clone())
        } else if let Some(text) = &data_text {
            let ct = headers
                .iter()
                .find(|h| h.key.eq_ignore_ascii_case("content-type"))
                .map(|h| h.value.to_ascii_lowercase());
            classify_body(text, ct.as_deref(), self.url_encoded)
        } else {
            Body::None
        };

        // A Content-Type that equals what the body would derive is redundant; drop it so the
        // stored request looks like what the user built in the UI.
        let derived = match &body {
            Body::Raw { language, .. } => Some(language.content_type()),
            Body::UrlEncoded(_) => Some("application/x-www-form-urlencoded"),
            _ => None,
        };
        if let Some(d) = derived {
            headers.retain(|h| {
                !(h.key.eq_ignore_ascii_case("content-type") && h.value.trim().eq_ignore_ascii_case(d))
            });
        }

        let name = format!("{} {}", method.as_str(), path_of(&base));
        Ok(Request {
            name,
            method,
            url: base,
            params,
            headers,
            body,
            auth,
            ..Default::default()
        })
    }
}

fn pick_url(positional: &[String]) -> Option<String> {
    positional
        .iter()
        .find(|p| p.contains("://"))
        .or_else(|| {
            positional
                .iter()
                .find(|p| p.starts_with("{{") || p.contains('.') || p.contains('/'))
        })
        .or_else(|| positional.first())
        .cloned()
}

fn path_of(base: &str) -> String {
    let rest = match base.find("://") {
        Some(i) => &base[i + 3..],
        None => base,
    };
    match rest.find('/') {
        Some(i) => rest[i..].to_string(),
        None => "/".to_string(),
    }
}

fn parse_header(v: &str) -> Option<KeyValue> {
    if let Some((k, val)) = v.split_once(':') {
        let k = k.trim();
        if k.is_empty() {
            return None;
        }
        return Some(KeyValue::new(k, val.trim()));
    }
    // curl: "Name;" sends an empty header
    v.strip_suffix(';').map(|k| KeyValue::new(k.trim(), ""))
}

fn parse_form_field(v: &str) -> KeyValue {
    match v.split_once('=') {
        Some((k, val)) => KeyValue::new(k, val),
        None => KeyValue::new(v, ""),
    }
}

/// `--data-urlencode` item -> already encoded `name=content` fragment (curl encodes only the
/// content; we encode the name too so the body can be decoded uniformly).
fn encode_urlencode_item(item: &str) -> String {
    match item.split_once('=') {
        Some((name, content)) if !name.is_empty() => encode_pairs(&[(name, content)]),
        Some((_, content)) => encoded(content),
        None => encoded(item),
    }
}

fn encoded(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn classify_body(text: &str, ct: Option<&str>, url_encoded: bool) -> Body {
    let kv_valid = !text.is_empty() && text.split('&').all(|s| s.contains('='));
    let form = |t: &str| {
        Body::UrlEncoded(
            form_urlencoded::parse(t.as_bytes())
                .map(|(k, v)| KeyValue::new(k, v))
                .collect(),
        )
    };
    let raw = |language: RawLanguage| Body::Raw {
        language,
        text: text.to_string(),
    };
    match ct {
        Some(c) if c.contains("json") => raw(RawLanguage::Json),
        Some(c) if c.contains("xml") => raw(RawLanguage::Xml),
        Some(c) if c.contains("html") => raw(RawLanguage::Html),
        Some(c) if c.contains("javascript") => raw(RawLanguage::JavaScript),
        Some(c) if c.contains("x-www-form-urlencoded") => {
            if url_encoded || kv_valid {
                form(text)
            } else {
                raw(RawLanguage::Text)
            }
        }
        Some(_) => raw(RawLanguage::Text),
        None => {
            let json_like = serde_json::from_str::<serde_json::Value>(text.trim())
                .map(|v| v.is_object() || v.is_array())
                .unwrap_or(false);
            if json_like && !url_encoded {
                raw(RawLanguage::Json)
            } else if url_encoded || kv_valid {
                form(text)
            } else {
                raw(RawLanguage::Text)
            }
        }
    }
}

fn add_header_if_missing(headers: &mut Vec<KeyValue>, name: &str, value: &str) {
    if !headers.iter().any(|h| h.key.eq_ignore_ascii_case(name)) {
        headers.push(KeyValue::new(name, value));
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn decode_basic(encoded: &str) -> Option<(String, String)> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (user, pass) = text.split_once(':')?;
    Some((user.to_string(), pass.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Auth, Body, KeyValue, RawLanguage};

    fn roundtrip(req: &Request) -> Request {
        parse_curl(&to_curl(req)).unwrap_or_else(|e| panic!("reparse failed: {e}\n{}", to_curl(req)))
    }

    /// Compares what would actually be sent: method, URL, effective headers, body, auth.
    fn assert_same_wire(a: &Request, b: &Request) {
        assert_eq!(a.method, b.method, "method");
        assert_eq!(
            http::build_url(a).unwrap().as_str(),
            http::build_url(b).unwrap().as_str(),
            "url"
        );
        let norm = |r: &Request| {
            let mut h: Vec<(String, String)> = http::effective_headers(r)
                .into_iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v))
                .collect();
            h.sort();
            h
        };
        assert_eq!(norm(a), norm(b), "headers");
        assert_eq!(a.body, b.body, "body");
        assert_eq!(a.auth, b.auth, "auth");
    }

    fn req(method: Method, url: &str) -> Request {
        Request {
            method,
            url: url.into(),
            ..Default::default()
        }
    }

    #[test]
    fn simple_get_splits_query() {
        let r = parse_curl("curl 'https://example.com/api/items?page=2&q=a%20b'").unwrap();
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.url, "https://example.com/api/items");
        assert_eq!(
            r.params,
            vec![KeyValue::new("page", "2"), KeyValue::new("q", "a b")]
        );
        assert_eq!(r.name, "GET /api/items");
        assert_eq!(r.body, Body::None);
    }

    #[test]
    fn chrome_bash_export_with_ansi_quotes_and_continuations() {
        let cmd = "curl 'https://api.example.com/people' \\\n  -H 'accept: application/json' \\\n  -H 'content-type: application/json' \\\n  --data-raw $'{\"name\":\"O\\'Brien\",\"tab\":\"a\\tb\"}' \\\n  --compressed";
        let r = parse_curl(cmd).unwrap();
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.name, "POST /people");
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Json,
                text: "{\"name\":\"O'Brien\",\"tab\":\"a\tb\"}".into()
            }
        );
        // derived Content-Type is redundant with the body and was removed
        assert_eq!(r.headers, vec![KeyValue::new("accept", "application/json")]);
    }

    #[test]
    fn ansi_c_decoding() {
        let chars: Vec<char> = "a\\x41\\u00e9\\n\\101'rest".chars().collect();
        let (out, next) = decode_ansi(&chars, 0);
        assert_eq!(out, "aAé\nA");
        assert_eq!(next, chars.len() - 4);
    }

    #[test]
    fn windows_cmd_caret_export() {
        let cmd = "curl ^\"https://example.com/api^\" ^\r\n  -H ^\"content-type: application/json^\" ^\r\n  --data-raw ^\"^{^\\^\"name^\\^\":^\\^\"O'Brien^\\^\"^}^\" ^\r\n  --compressed";
        let r = parse_curl(cmd).unwrap();
        assert_eq!(r.url, "https://example.com/api");
        assert_eq!(r.method, Method::Post);
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Json,
                text: "{\"name\":\"O'Brien\"}".into()
            }
        );
    }

    #[test]
    fn method_headers_and_bearer_extraction() {
        let r = parse_curl(
            "curl -X put --url https://x.test/a -H 'Authorization: bearer tok123' -HX-Trace:1 -sSLk",
        )
        .unwrap();
        assert_eq!(r.method, Method::Put);
        assert_eq!(
            r.auth,
            Auth::Bearer {
                token: "tok123".into()
            }
        );
        assert_eq!(r.headers, vec![KeyValue::new("X-Trace", "1")]);
    }

    #[test]
    fn basic_auth_from_user_flag_and_header() {
        let r = parse_curl("curl -u 'alice:p:ss' https://x.test/").unwrap();
        assert_eq!(
            r.auth,
            Auth::Basic {
                username: "alice".into(),
                password: "p:ss".into()
            }
        );
        let r = parse_curl("curl https://x.test/ -H 'Authorization: Basic dTpw'").unwrap();
        assert_eq!(
            r.auth,
            Auth::Basic {
                username: "u".into(),
                password: "p".into()
            }
        );
        assert!(r.headers.is_empty());
    }

    #[test]
    fn get_flag_moves_data_to_query() {
        let r =
            parse_curl("curl -G https://x.test/search -d 'q=rust lang' --data-urlencode 'tag=a&b'").unwrap();
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.body, Body::None);
        assert_eq!(
            r.params,
            vec![KeyValue::new("q", "rust lang"), KeyValue::new("tag", "a&b")]
        );
    }

    #[test]
    fn head_flag_and_ignored_flags_with_values_before_url() {
        let r = parse_curl(
            "curl -o out.txt -m 10 --connect-timeout 5 -I https://x.test/health -w '%{http_code}'",
        )
        .unwrap();
        assert_eq!(r.method, Method::Head);
        assert_eq!(r.url, "https://x.test/health");
        assert!(r.headers.is_empty());
    }

    #[test]
    fn data_urlencode_spaces_and_ampersand_and_redundant_content_type() {
        let r = parse_curl(
            "curl https://x.test/f -H 'Content-Type: application/x-www-form-urlencoded' --data-urlencode 'name=A B & C' --data-urlencode 'x=1'",
        )
        .unwrap();
        assert_eq!(r.method, Method::Post);
        assert_eq!(
            r.body,
            Body::UrlEncoded(vec![KeyValue::new("name", "A B & C"), KeyValue::new("x", "1")])
        );
        assert!(r.headers.is_empty());
    }

    #[test]
    fn form_fields_keep_file_references_literal() {
        let r = parse_curl(
            "curl -F 'title=Hello World' -F 'upload=@/tmp/a.png;type=image/png' https://x.test/up",
        )
        .unwrap();
        assert_eq!(r.method, Method::Post);
        assert_eq!(
            r.body,
            Body::FormData(vec![
                KeyValue::new("title", "Hello World"),
                KeyValue::new("upload", "@/tmp/a.png;type=image/png"),
            ])
        );
    }

    #[test]
    fn cookie_user_agent_referer() {
        let r =
            parse_curl("curl https://x.test -b 'a=1' --cookie 'b=2' -A 'Mozilla/5.0' -e https://ref.test/")
                .unwrap();
        assert_eq!(
            r.headers,
            vec![
                KeyValue::new("User-Agent", "Mozilla/5.0"),
                KeyValue::new("Referer", "https://ref.test/"),
                KeyValue::new("Cookie", "a=1; b=2"),
            ]
        );
    }

    #[test]
    fn json_body_detected_without_content_type_and_text_otherwise() {
        let r = parse_curl("curl https://x.test -d '{\"a\": [1,2]}'").unwrap();
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Json,
                text: "{\"a\": [1,2]}".into()
            }
        );
        let r = parse_curl("curl https://x.test -d '123'").unwrap();
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Text,
                text: "123".into()
            }
        );
        let r = parse_curl("curl https://x.test -d 'hello there' -H 'Content-Type: text/plain'").unwrap();
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Text,
                text: "hello there".into()
            }
        );
    }

    #[test]
    fn errors_for_bad_input() {
        assert!(parse_curl("curl -X FROB https://x.test").is_err());
        assert!(parse_curl("wget https://x.test").is_err());
        assert!(parse_curl("curl -H").is_err());
        assert!(parse_curl("curl -sS").is_err());
        assert!(parse_curl("").is_err());
    }

    #[test]
    fn to_curl_shape_and_escaping() {
        let r = Request {
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "it's ok".into(),
            },
            headers: vec![KeyValue::new("X-Note", "can't")],
            ..req(Method::Post, "https://x.test/it's")
        };
        let out = to_curl(&r);
        assert!(out.starts_with("curl --location --request POST 'https://x.test/it'\\''s'"));
        assert!(out.contains("--header 'X-Note: can'\\''t'"));
        assert!(out.ends_with("--data-raw 'it'\\''s ok'"));
        assert!(out.contains(" \\\n  "));
    }

    #[test]
    fn roundtrip_json_post_with_bearer_and_disabled_rows() {
        let mut headers = vec![KeyValue::new("X-Trace", "abc"), KeyValue::new("X-Off", "1")];
        headers[1].enabled = false;
        let r = Request {
            headers,
            auth: Auth::Bearer {
                token: "t0k'en".into(),
            },
            body: Body::Raw {
                language: RawLanguage::Json,
                text: "{\"msg\":\"it's \\\"quoted\\\"\"}".into(),
            },
            params: vec![KeyValue::new("page", "2"), KeyValue::new("q", "a b")],
            ..req(Method::Post, "https://api.test/v1/things")
        };
        let back = roundtrip(&r);
        assert_same_wire(&r, &back);
        assert_eq!(back.name, "POST /v1/things");
        assert!(!to_curl(&r).contains("X-Off"));
    }

    #[test]
    fn roundtrip_urlencoded_formdata_and_basic_auth() {
        let form = Request {
            body: Body::UrlEncoded(vec![KeyValue::new("a b", "x&y=z"), KeyValue::new("n", "ü")]),
            ..req(Method::Put, "http://localhost:8080/form?k=v")
        };
        assert_same_wire(&form, &roundtrip(&form));

        let multi = Request {
            body: Body::FormData(vec![
                KeyValue::new("title", "Hi 'there'"),
                KeyValue::new("at", "@literal"),
            ]),
            auth: Auth::Basic {
                username: "alice".into(),
                password: "s3cret!".into(),
            },
            ..req(Method::Post, "https://x.test/upload")
        };
        let back = roundtrip(&multi);
        assert_same_wire(&multi, &back);
        assert!(to_curl(&multi).contains("--form-string 'at=@literal'"));
    }

    #[test]
    fn roundtrip_plain_get_and_head_and_text_body() {
        let g = req(Method::Get, "https://x.test/a/b?z=1&y=two+words");
        let back = roundtrip(&g);
        assert_eq!(back.method, Method::Get);
        assert_same_wire(&g, &back);

        let h = req(Method::Head, "https://x.test/");
        assert_same_wire(&h, &roundtrip(&h));

        let t = Request {
            body: Body::Raw {
                language: RawLanguage::Text,
                text: "line1\nline2 \\ 'q'".into(),
            },
            ..req(Method::Patch, "https://x.test/t")
        };
        assert_same_wire(&t, &roundtrip(&t));
    }

    #[test]
    fn to_curl_falls_back_to_raw_url_when_invalid() {
        let r = req(Method::Get, "http://[bad");
        assert!(to_curl(&r).contains("'http://[bad'"));
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    use crate::model::{Body, RawLanguage};

    #[test]
    fn caret_inside_bash_quotes_is_kept() {
        let cmd = "curl 'https://x.test/a' --data-raw 'a^\"b'";
        let r = parse_curl(cmd).unwrap();
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Text,
                text: "a^\"b".into()
            }
        );
    }

    #[test]
    fn caret_quote_in_double_quotes_is_kept() {
        let r = parse_curl("curl \"https://x.test/?q=a^b\" -d 'x=^\"y'").unwrap();
        assert_eq!(r.url, "https://x.test/");
        assert_eq!(r.params, vec![KeyValue::new("q", "a^b")]);
        assert_eq!(r.body, Body::UrlEncoded(vec![KeyValue::new("x", "^\"y")]));
    }

    #[test]
    fn ansi_c_quote_with_escaped_quote_keeps_caret() {
        let r = parse_curl("curl 'https://x.test/' --data-raw $'it\\'s ^\"x\"'").unwrap();
        assert_eq!(
            r.body,
            Body::Raw {
                language: RawLanguage::Text,
                text: "it's ^\"x\"".into()
            }
        );
    }

    #[test]
    fn connect_to_value_is_not_the_url() {
        let r =
            parse_curl("curl --connect-to a.example.com:443:b.example.com:8443 https://api.example.com/v1")
                .unwrap();
        assert_eq!(r.url, "https://api.example.com/v1");
    }
}
