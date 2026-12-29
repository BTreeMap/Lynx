//! HTTP/1.1 subset: GET, HEAD, no body, keep-alive, pipelining. Rest is refused and connection closed.

use std::borrow::Cow;
use std::time::SystemTime;

use axum::http::StatusCode;

pub const MAX_HEAD: usize = 16 * 1024;
pub const MAX_HEADERS: usize = 64;

pub struct Reply {
    line: &'static [u8],
    extra: &'static [u8],
    length: &'static [u8],
    body: &'static [u8],
}

impl Reply {
    const TEXT: &'static [u8] = b"content-type: text/plain; charset=utf-8\r\n";
    /// Browsers keep 410 for good without this, and proxies keep 404: link that comes back would stay dead.
    const TEXT_FOR_NOW: &'static [u8] =
        b"content-type: text/plain; charset=utf-8\r\ncache-control: no-store\r\n";
    pub const HEALTH: Self = Self {
        line: b"HTTP/1.1 200 OK\r\n",
        extra: b"content-type: application/json\r\n",
        length: b"15",
        body: b"{\"status\":\"OK\"}",
    };
    pub const BAD_REQUEST: Self = Self {
        line: b"HTTP/1.1 400 Bad Request\r\n",
        extra: Self::TEXT,
        length: b"11",
        body: b"Bad request",
    };
    pub const NOT_FOUND: Self = Self {
        line: b"HTTP/1.1 404 Not Found\r\n",
        extra: Self::TEXT_FOR_NOW,
        length: b"33",
        body: b"There is no link at this address.",
    };
    pub const METHOD_NOT_ALLOWED: Self = Self {
        line: b"HTTP/1.1 405 Method Not Allowed\r\n",
        extra: b"allow: GET, HEAD\r\n",
        length: b"0",
        body: b"",
    };
    pub const GONE: Self = Self {
        line: b"HTTP/1.1 410 Gone\r\n",
        extra: Self::TEXT_FOR_NOW,
        length: b"30",
        body: b"This link is no longer active.",
    };
    pub const TOO_LARGE: Self = Self {
        line: b"HTTP/1.1 431 Request Header Fields Too Large\r\n",
        extra: Self::TEXT,
        length: b"24",
        body: b"Request header too large",
    };
    pub const INTERNAL: Self = Self {
        line: b"HTTP/1.1 500 Internal Server Error\r\n",
        extra: Self::TEXT,
        length: b"21",
        body: b"Internal server error",
    };
}

/// Temporary ones say so to proxies as well: Cloudflare keeps 302 and 303 of `/a.pdf` for 20 minutes otherwise.
pub fn redirect_line(status: StatusCode) -> &'static [u8] {
    match status.as_u16() {
        301 => b"HTTP/1.1 301 Moved Permanently\r\n",
        302 => b"HTTP/1.1 302 Found\r\ncache-control: no-store\r\n",
        303 => b"HTTP/1.1 303 See Other\r\ncache-control: no-store\r\n",
        307 => b"HTTP/1.1 307 Temporary Redirect\r\ncache-control: no-store\r\n",
        _ => b"HTTP/1.1 308 Permanent Redirect\r\n",
    }
}

#[derive(Clone, Copy)]
pub struct Framing {
    pub head_only: bool,
    pub close: bool,
}

fn common(out: &mut Vec<u8>, date: &Date, close: bool) {
    out.extend_from_slice(b"date: ");
    out.extend_from_slice(&date.text);
    out.extend_from_slice(b"\r\n");
    if close {
        out.extend_from_slice(b"connection: close\r\n");
    }
}

pub fn write_reply(out: &mut Vec<u8>, date: &Date, reply: Reply, framing: Framing) {
    out.extend_from_slice(reply.line);
    common(out, date, framing.close);
    out.extend_from_slice(reply.extra);
    out.extend_from_slice(b"content-length: ");
    out.extend_from_slice(reply.length);
    out.extend_from_slice(b"\r\n\r\n");
    if !framing.head_only {
        out.extend_from_slice(reply.body);
    }
}

pub fn write_redirect(
    out: &mut Vec<u8>,
    date: &Date,
    line: &'static [u8],
    location: &[u8],
    close: bool,
) {
    out.extend_from_slice(line);
    common(out, date, close);
    out.extend_from_slice(b"location: ");
    out.extend_from_slice(location);
    out.extend_from_slice(b"\r\ncontent-length: 0\r\n\r\n");
}

pub enum Ask<'a> {
    Health(Framing),
    Code(Cow<'a, str>, Framing),
    Refuse(Reply, Framing),
}

pub fn read_request<'a>(request: &httparse::Request<'_, 'a>) -> Ask<'a> {
    let mut close = request.version != Some(1);
    for header in request.headers.iter() {
        let name = header.name;
        if name.eq_ignore_ascii_case("connection") {
            close |= has_token(header.value, b"close");
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-length") && header.value != b"0")
        {
            // Unread body would hide where next request starts.
            let framing = Framing {
                head_only: false,
                close: true,
            };
            return Ask::Refuse(Reply::BAD_REQUEST, framing);
        }
    }
    let head_only = match request.method {
        Some("GET") => false,
        Some("HEAD") => true,
        _ => {
            let framing = Framing {
                head_only: false,
                close,
            };
            return Ask::Refuse(Reply::METHOD_NOT_ALLOWED, framing);
        }
    };
    let framing = Framing { head_only, close };
    let target = request.path.unwrap_or("");
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let Some(raw) = path.strip_prefix('/') else {
        return Ask::Refuse(Reply::BAD_REQUEST, framing);
    };
    if raw.is_empty() {
        return Ask::Health(framing);
    }
    match percent_encoding::percent_decode_str(raw).decode_utf8() {
        Ok(code) => Ask::Code(code, framing),
        Err(_) => Ask::Refuse(Reply::BAD_REQUEST, framing),
    }
}

fn has_token(value: &[u8], token: &[u8]) -> bool {
    value
        .split(|byte| *byte == b',')
        .any(|part| part.trim_ascii().eq_ignore_ascii_case(token))
}

/// Read once per batch of requests, formatted once per second.
pub struct Date {
    pub second: u64,
    text: [u8; 29],
}

impl Default for Date {
    fn default() -> Self {
        Self {
            second: u64::MAX,
            text: [b' '; 29],
        }
    }
}

impl Date {
    pub fn refresh(&mut self) {
        let now = SystemTime::now();
        let second = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        if second != self.second {
            self.second = second;
            self.text
                .copy_from_slice(httpdate::fmt_http_date(now).as_bytes());
        }
    }
}
