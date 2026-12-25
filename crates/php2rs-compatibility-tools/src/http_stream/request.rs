//! The request, in PHP's order.

use std::iter;

use crate::http_stream::context::Options;
use crate::http_stream::events::Events;
use crate::http_stream::ini::ini;
use crate::http_stream::notification::{Notification, NotifyCode};
use crate::http_stream::url::Target;
use crate::value::error_handler::ErrorLevel;
use crate::value::string::trim;
use crate::value::{Value, base64};

/// What one request sends, from the context; a redirect changes it.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the context option `request_fulluri` and whether a proxy is used"
)]
pub struct Request {
    pub method: Vec<u8>,
    pub content: Vec<u8>,
    /// The option `header` as one text.
    pub header: Vec<u8>,
    version: f64,
    user_agent: Option<Vec<u8>>,
    from: Option<Vec<u8>>,
    full_uri: bool,
    is_proxied: bool,
}

impl Request {
    pub fn new(http: Options<'_>) -> Self {
        let ini = ini();
        let filled = |text: Vec<u8>| Some(text).filter(|text| !text.is_empty());
        Self {
            method: http
                .string("method")
                .filter(|method| !method.is_empty())
                .unwrap_or(b"GET")
                .to_vec(),
            content: http.string("content").unwrap_or_default().to_vec(),
            header: header_text(http.get("header")),
            version: http.float("protocol_version").unwrap_or(1.1),
            user_agent: if http.get("user_agent").is_some() {
                http.string("user_agent").map(<[u8]>::to_vec)
            } else {
                ini.user_agent
            }
            .and_then(filled),
            from: ini.from.and_then(filled),
            full_uri: http.truthy("request_fulluri", false),
            is_proxied: proxy(http).is_some(),
        }
    }

    /// The request for a redirect from `old` to `new` with status `code`.
    pub fn redirected(mut self, code: i64, old: &Target, new: &Target) -> Self {
        if !matches!(code, 307 | 308) {
            if self.method != b"HEAD" {
                self.method = b"GET".to_vec();
            }
            self.content.clear();
            self.remove(&[b"content-type", b"content-length"]);
        }
        if !old.same_server(new) {
            self.remove(&[b"cookie", b"authorization"]);
            // The proxy stays the same
            if !self.is_proxied {
                self.remove(&[b"proxy-authorization"]);
            }
        }
        self
    }

    /// Removes the lines of these headers. Unlike [`Self::has`], a name may
    /// have white space on both sides.
    fn remove(&mut self, names: &[&[u8]]) {
        let kept: Vec<&[u8]> = lines(&self.header)
            .filter(|line| {
                let name = line.split(|&byte| byte == b':').next().unwrap_or(line);
                name.len() == line.len()
                    || !names
                        .iter()
                        .any(|other| name.trim_ascii().eq_ignore_ascii_case(other))
            })
            .collect();
        let kept = kept.join(b"\r\n".as_slice());
        self.header = trim(&kept).to_vec();
    }

    /// Whether the option `header` has `name`: at the start of a line and
    /// right before a colon.
    fn has(&self, name: &str) -> bool {
        lines(&self.header).any(|line| is_header(line, name))
    }

    /// Takes the first `Proxy-Authorization` line out, for the request to
    /// the proxy.
    pub fn take_proxy_authorization(&mut self) -> Option<Vec<u8>> {
        let mut lines: Vec<&[u8]> = lines(&self.header).collect();
        let at = lines
            .iter()
            .position(|line| is_header(line, "Proxy-Authorization"))?;
        let line = lines.remove(at).to_vec();
        self.header = lines.join(b"\r\n".as_slice());
        Some(line)
    }

    /// The request's bytes. Tells the callback that the URL's credentials
    /// are sent, and raises PHP's notice for content without a type.
    pub fn bytes(&self, target: &Target, events: &mut Events) -> Vec<u8> {
        let mut out = self.method.clone();
        out.push(b' ');
        if self.full_uri {
            out.extend_from_slice(&target.text);
        } else {
            out.extend(target.path_and_query());
        }
        out.extend_from_slice(format!(" HTTP/{:.1}\r\n", self.version).as_bytes());
        let mut line = |name: &str, value: &[u8]| {
            for part in [name.as_bytes(), b": ", value, b"\r\n"] {
                out.extend_from_slice(part);
            }
        };

        if let Some(credentials) = &target.credentials
            && !self.has("Authorization")
        {
            let value = format!("Basic {}", base64::encode(credentials));
            line("Authorization", value.as_bytes());
            events.notify(&Notification::new(NotifyCode::AuthRequired));
        }
        if let Some(from) = &self.from
            && !self.has("From")
        {
            line("From", from);
        }
        if !self.has("Host") {
            line("Host", &target.host_header());
        }
        if !self.has("Connection") {
            line("Connection", b"close");
        }
        if let Some(user_agent) = &self.user_agent
            && !self.has("User-Agent")
        {
            line("User-Agent", user_agent);
        }
        if !self.content.is_empty() && !self.has("Content-Length") {
            line("Content-Length", self.content.len().to_string().as_bytes());
        }
        if !self.header.is_empty() {
            out.extend_from_slice(&self.header);
            out.extend_from_slice(b"\r\n");
        }
        if !self.content.is_empty() && !self.has("Content-Type") {
            out.extend_from_slice(b"Content-Type: application/x-www-form-urlencoded\r\n");
            events.trigger(
                ErrorLevel::Notice,
                "fopen(): Content-type not specified assuming application/x-www-form-urlencoded",
            );
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&self.content);
        out
    }
}

/// The option `proxy`, unless it is empty.
pub fn proxy(http: Options<'_>) -> Option<&[u8]> {
    http.string("proxy").filter(|proxy| !proxy.is_empty())
}

/// The option `header`: a text, or a list whose strings are its lines.
fn header_text(header: Option<&Value>) -> Vec<u8> {
    let text = match header {
        Some(Value::String(text)) => text.as_bytes().to_vec(),
        Some(Value::Array(list)) => {
            let lines: Vec<&[u8]> = list
                .values()
                .filter_map(|line| match line {
                    Value::String(line) => Some(line.as_bytes()),
                    _ => None,
                })
                .collect();
            lines.join(b"\r\n".as_slice())
        }
        _ => return Vec::new(),
    };
    trim(&text).to_vec()
}

/// The parts of `text` between CRLFs.
fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(text);
    iter::from_fn(move || {
        let text = rest.take()?;
        match text.windows(2).position(|window| window == b"\r\n") {
            Some(at) => {
                rest = Some(&text[at + 2..]);
                Some(&text[..at])
            }
            None => Some(text),
        }
    })
}

/// Whether `line` is `name` and a colon.
fn is_header(line: &[u8], name: &str) -> bool {
    line.split_at_checked(name.len())
        .is_some_and(|(start, rest)| {
            start.eq_ignore_ascii_case(name.as_bytes()) && rest.starts_with(b":")
        })
}
