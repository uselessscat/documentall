//! Minimal loopback-only HTTP adapter on top of `tiny_http`.
//!
//! It binds `127.0.0.1` exclusively, bounds request bodies, rejects foreign
//! `Host` headers (DNS rebinding) and adds the security headers shared by every
//! response. Routing and policy belong to the caller's handler. Requests are
//! handled one at a time, so writes issued through one server never overlap.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr};

use tiny_http::{Header, Response, Server};

/// Maximum accepted request body in bytes.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
img-src 'self' data:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; \
base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    /// Raw (still percent-encoded) path without query string.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            content_type: content_type.to_string(),
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

pub struct LoopbackServer {
    server: Server,
    port: u16,
}

impl LoopbackServer {
    /// Bind `127.0.0.1:port`; port `0` picks an ephemeral one.
    pub fn bind(port: u16) -> Result<Self, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let server = Server::http(address)
            .map_err(|err| format!("Could not listen on 127.0.0.1:{port}: {err}"))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|address| address.port())
            .ok_or_else(|| "Could not determine the local port".to_string())?;
        Ok(Self { server, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Serve requests sequentially until the listener fails.
    pub fn serve(&self, mut handler: impl FnMut(&HttpRequest) -> HttpResponse) -> String {
        loop {
            let mut raw = match self.server.recv() {
                Ok(request) => request,
                Err(err) => return format!("Local server stopped: {err}"),
            };
            let response = match self.read_request(&mut raw) {
                Ok(request) => handler(&request),
                Err(response) => response,
            };
            // The client may already be gone; that must not stop the server.
            let _ = raw.respond(into_raw(response));
        }
    }

    fn read_request(&self, raw: &mut tiny_http::Request) -> Result<HttpRequest, HttpResponse> {
        let plain = |status, message: &str| {
            HttpResponse::new(status, "text/plain; charset=utf-8", message.as_bytes())
        };
        let headers: Vec<(String, String)> = raw
            .headers()
            .iter()
            .map(|header| (header.field.to_string(), header.value.to_string()))
            .collect();
        let mut request = HttpRequest {
            method: raw.method().to_string(),
            path: raw
                .url()
                .split(['?', '#'])
                .next()
                .unwrap_or("/")
                .to_string(),
            headers,
            body: Vec::new(),
        };
        if !self.is_local_authority(request.header("host").unwrap_or("")) {
            return Err(plain(403, "forbidden host"));
        }
        if raw.body_length().is_some_and(|len| len > MAX_BODY_BYTES) {
            return Err(plain(413, "request body too large"));
        }
        let mut body = Vec::new();
        if raw
            .as_reader()
            .take(MAX_BODY_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .is_err()
        {
            return Err(plain(400, "could not read request body"));
        }
        if body.len() > MAX_BODY_BYTES {
            return Err(plain(413, "request body too large"));
        }
        request.body = body;
        Ok(request)
    }

    /// `host:port` values that name this server.
    pub fn is_local_authority(&self, authority: &str) -> bool {
        authority == format!("127.0.0.1:{}", self.port)
            || authority.eq_ignore_ascii_case(&format!("localhost:{}", self.port))
    }
}

fn into_raw(response: HttpResponse) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut raw = Response::from_data(response.body).with_status_code(response.status);
    let own_policy = response
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Content-Security-Policy"));
    let mut headers: Vec<(&str, String)> = vec![
        ("Content-Type", response.content_type),
        ("Cache-Control", "no-store".to_string()),
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("X-Frame-Options", "DENY".to_string()),
        ("Referrer-Policy", "same-origin".to_string()),
        ("Cross-Origin-Resource-Policy", "same-origin".to_string()),
    ];
    if !own_policy {
        headers.push((
            "Content-Security-Policy",
            CONTENT_SECURITY_POLICY.to_string(),
        ));
    }
    headers.extend(response.headers);
    for (name, value) in headers {
        if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            raw.add_header(header);
        }
    }
    raw
}

/// Decode `%XX` escapes; `None` for malformed escapes or invalid UTF-8.
pub fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = raw.get(index + 1..index + 3)?;
            if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Open `url` with the platform's default browser without waiting for it.
pub fn open_browser(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_is_strict() {
        assert_eq!(percent_decode("a%20b/c").as_deref(), Some("a b/c"));
        assert_eq!(percent_decode("%C3%B1").as_deref(), Some("ñ"));
        assert_eq!(percent_decode("%2"), None);
        assert_eq!(percent_decode("%+1"), None);
        assert_eq!(percent_decode("%ff"), None);
        assert_eq!(percent_decode("%ñ"), None);
    }
}
