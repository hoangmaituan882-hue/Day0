use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use day0_core::backup::parse_and_verify_backup;
use serde_json::json;

use crate::store::{BackupStore, StoreError};

pub const SERVICE_NAME: &str = "day0-server";
pub const SERVICE_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 20 * 1024 * 1024;
const MAX_CONCURRENT_CONNS: usize = 64;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(15);
const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(5 * 60);
const RATE_LIMIT_MAX_FAILURES: usize = 10;
const MAX_TRACKED_IPS: usize = 4096;

/// 恒定时间字节比较，避免时序侧信道泄露令牌。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    std::hint::black_box(diff) == 0
}

struct RateLimiter {
    failures: HashMap<IpAddr, Vec<Instant>>,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            failures: HashMap::new(),
        }
    }

    fn is_limited(&mut self, ip: IpAddr, now: Instant) -> bool {
        let Some(entries) = self.failures.get_mut(&ip) else {
            return false;
        };
        entries.retain(|t| now.saturating_duration_since(*t) < RATE_LIMIT_WINDOW);
        if entries.is_empty() {
            self.failures.remove(&ip);
            return false;
        }
        entries.len() >= RATE_LIMIT_MAX_FAILURES
    }

    fn record_failure(&mut self, ip: IpAddr, now: Instant) {
        if !self.failures.contains_key(&ip) && self.failures.len() >= MAX_TRACKED_IPS {
            self.failures.retain(|_, v| {
                v.retain(|t| now.saturating_duration_since(*t) < RATE_LIMIT_WINDOW);
                !v.is_empty()
            });
            while self.failures.len() >= MAX_TRACKED_IPS {
                let oldest_ip = self
                    .failures
                    .iter()
                    .min_by_key(|(_, v)| v.iter().max().copied().unwrap_or(now))
                    .map(|(k, _)| *k);
                match oldest_ip {
                    Some(victim) => {
                        self.failures.remove(&victim);
                    }
                    None => break,
                }
            }
        }
        let entries = self.failures.entry(ip).or_default();
        entries.retain(|t| now.saturating_duration_since(*t) < RATE_LIMIT_WINDOW);
        entries.push(now);
    }
}

pub struct ServerState {
    pub store: Mutex<BackupStore>,
    token: String,
    ics_token: String,
    web_dir: Option<PathBuf>,
    rate_limiter: Mutex<RateLimiter>,
}

impl ServerState {
    pub fn new(
        store: BackupStore,
        token: String,
        ics_token: String,
        web_dir: Option<PathBuf>,
    ) -> Self {
        let canonical_web_dir = web_dir.and_then(|dir| {
            let canon = fs::canonicalize(&dir).ok()?;
            if canon.is_dir() { Some(canon) } else { None }
        });
        Self {
            store: Mutex::new(store),
            token,
            ics_token,
            web_dir: canonical_web_dir,
            rate_limiter: Mutex::new(RateLimiter::new()),
        }
    }

    pub fn has_web_dir(&self) -> bool {
        self.web_dir.is_some()
    }

    fn is_rate_limited(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        self.rate_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_limited(ip, now)
    }

    fn record_auth_failure(&self, ip: IpAddr) {
        let now = Instant::now();
        self.rate_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_failure(ip, now);
    }
}

pub fn run_server(addr: &str, state: Arc<ServerState>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    serve_listener(listener, state)
}

pub fn serve_listener(listener: TcpListener, state: Arc<ServerState>) -> std::io::Result<()> {
    let active_conns = Arc::new(AtomicUsize::new(0));
    for incoming in listener.incoming() {
        let mut stream = match incoming {
            Ok(s) => s,
            Err(e) => {
                eprintln!("accept error: {e}");
                continue;
            }
        };
        let prev = active_conns.fetch_add(1, Ordering::AcqRel);
        if prev >= MAX_CONCURRENT_CONNS {
            active_conns.fetch_sub(1, Ordering::AcqRel);
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = write_http_response(
                &mut stream,
                &HttpResponse::error(503, "server busy"),
                false,
            );
            continue;
        }
        let peer_ip = stream
            .peer_addr()
            .map(|a| a.ip())
            .unwrap_or(IpAddr::from([0, 0, 0, 0]));
        let state = Arc::clone(&state);
        let counter = Arc::clone(&active_conns);
        thread::spawn(move || {
            struct ConnGuard(Arc<AtomicUsize>);
            impl Drop for ConnGuard {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::AcqRel);
                }
            }
            let _guard = ConnGuard(counter);
            handle_connection(stream, peer_ip, &state);
        });
    }
    Ok(())
}

struct HttpRequestHead {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    content_length: Option<usize>,
}

struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    extra_headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn json(status: u16, value: serde_json::Value) -> Self {
        let body = serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            reason: status_reason(status),
            content_type: "application/json; charset=utf-8",
            extra_headers: Vec::new(),
            body,
        }
    }

    fn raw_json(status: u16, body: String) -> Self {
        Self {
            status,
            reason: status_reason(status),
            content_type: "application/json; charset=utf-8",
            extra_headers: Vec::new(),
            body: body.into_bytes(),
        }
    }

    fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(status, json!({ "error": message.into() }))
    }

    fn rate_limited() -> Self {
        let mut resp = Self::error(429, "too many authentication failures");
        resp.extra_headers.push(("Retry-After", "300".to_string()));
        resp
    }
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

fn store_error_response(err: StoreError) -> HttpResponse {
    match err {
        StoreError::InvalidPayload(msg) => HttpResponse::error(400, msg),
        StoreError::HeadConflict { head_rev } => HttpResponse::json(
            409,
            json!({
                "error": "head_rev conflict",
                "head_rev": head_rev.unwrap_or(0),
            }),
        ),
        StoreError::Internal(msg) => HttpResponse::error(500, msg),
    }
}

pub fn handle_connection(mut stream: TcpStream, peer_ip: IpAddr, state: &ServerState) {
    let deadline = Instant::now() + SOCKET_TIMEOUT;
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));

    let (resp, head_only) = match read_http_head(&mut stream, deadline) {
        Ok((head, leftover)) => {
            let client_ip = resolve_client_ip(peer_ip, &head.headers);
            let head_only = head.method == "HEAD";
            let resp = route_request(&mut stream, &head, &leftover, deadline, client_ip, state);
            (resp, head_only)
        }
        Err(resp) => (resp, false),
    };

    let _ = write_http_response(&mut stream, &resp, head_only);
}

/// 仅当直连来源为本机回环（反代 Caddy / Nginx / Cloudflare Tunnel）时解析代理客户端 IP：
/// 优先取 `X-Forwarded-For` 最右侧合法 IP（由受信任本机反代追加，防客户端伪造最左侧头），
/// 仅当 `X-Forwarded-For` 无合法 IP 时回退 `X-Real-IP`。
fn resolve_client_ip(peer_ip: IpAddr, headers: &HashMap<String, String>) -> IpAddr {
    if !peer_ip.is_loopback() {
        return peer_ip;
    }
    if let Some(xff) = headers.get("x-forwarded-for")
        && let Some(rightmost) = xff
            .rsplit(',')
            .find_map(|s| s.trim().parse::<IpAddr>().ok())
    {
        return rightmost;
    }
    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        return real_ip;
    }
    peer_ip
}

fn remaining_before_deadline(deadline: Instant) -> Result<Duration, HttpResponse> {
    match deadline.checked_duration_since(Instant::now()) {
        Some(rem) if !rem.is_zero() => Ok(rem),
        _ => Err(HttpResponse::error(408, "request timeout")),
    }
}

fn read_http_head(
    stream: &mut TcpStream,
    deadline: Instant,
) -> Result<(HttpRequestHead, Vec<u8>), HttpResponse> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];

    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(HttpResponse::error(400, "request headers too large"));
        }
        let rem = remaining_before_deadline(deadline)?;
        let _ = stream.set_read_timeout(Some(rem));
        match stream.read(&mut tmp) {
            Ok(0) => return Err(HttpResponse::error(400, "empty request")),
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > MAX_HEADER_BYTES && find_header_end(&buf).is_none() {
                    return Err(HttpResponse::error(400, "request headers too large"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(HttpResponse::error(408, "request timeout"));
            }
            Err(_) => return Err(HttpResponse::error(400, "failed reading request headers")),
        }
    };

    let header_bytes = &buf[..header_end];
    if header_bytes.len() > MAX_HEADER_BYTES {
        return Err(HttpResponse::error(400, "request headers too large"));
    }

    let header_str = std::str::from_utf8(header_bytes)
        .map_err(|_| HttpResponse::error(400, "invalid header encoding"))?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpResponse::error(400, "missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "missing method"))?
        .to_string();
    let raw_target = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "missing target"))?;
    let _version = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "missing http version"))?;
    let path = raw_target
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(raw_target)
        .to_string();

    let mut headers: HashMap<String, String> = HashMap::new();
    let mut content_length: Option<usize> = None;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, val)) = line.split_once(':') else {
            return Err(HttpResponse::error(400, "malformed header"));
        };
        let key = name.trim().to_ascii_lowercase();
        let value = val.trim().to_string();
        if key == "content-length" {
            let parsed = value
                .parse::<usize>()
                .map_err(|_| HttpResponse::error(400, "invalid Content-Length"))?;
            if let Some(prev) = content_length
                && prev != parsed
            {
                return Err(HttpResponse::error(400, "conflicting Content-Length"));
            }
            if parsed > MAX_BODY_BYTES {
                return Err(HttpResponse::error(413, "payload too large"));
            }
            content_length = Some(parsed);
        }
        if key == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
            return Err(HttpResponse::error(
                411,
                "chunked transfer-encoding is not supported; send Content-Length",
            ));
        }
        if key == "x-forwarded-for" {
            headers
                .entry(key)
                .and_modify(|existing| {
                    existing.push_str(", ");
                    existing.push_str(&value);
                })
                .or_insert(value);
        } else {
            headers.insert(key, value);
        }
    }

    let body_start = header_end + 4;
    let leftover = if buf.len() > body_start {
        buf[body_start..].to_vec()
    } else {
        Vec::new()
    };

    Ok((
        HttpRequestHead {
            method,
            path,
            headers,
            content_length,
        },
        leftover,
    ))
}

fn read_http_body(
    stream: &mut TcpStream,
    leftover: &[u8],
    content_length: Option<usize>,
    deadline: Instant,
) -> Result<Vec<u8>, HttpResponse> {
    let Some(expected_len) = content_length else {
        return Ok(Vec::new());
    };
    let mut body = Vec::with_capacity(expected_len.min(64 * 1024));
    if !leftover.is_empty() {
        let take = leftover.len().min(expected_len);
        body.extend_from_slice(&leftover[..take]);
    }
    let mut tmp = [0u8; 4096];
    while body.len() < expected_len {
        let rem = remaining_before_deadline(deadline)?;
        let _ = stream.set_read_timeout(Some(rem));
        let remaining = expected_len - body.len();
        let to_read = remaining.min(tmp.len());
        match stream.read(&mut tmp[..to_read]) {
            Ok(0) => return Err(HttpResponse::error(400, "unexpected EOF in request body")),
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(HttpResponse::error(408, "request timeout"));
            }
            Err(_) => return Err(HttpResponse::error(400, "failed reading request body")),
        }
    }
    Ok(body)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn write_http_response(
    stream: &mut TcpStream,
    resp: &HttpResponse,
    head_only: bool,
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         X-Content-Type-Options: nosniff\r\n\
         X-Frame-Options: DENY\r\n\
         Cache-Control: no-store\r\n",
        resp.status,
        resp.reason,
        resp.content_type,
        resp.body.len()
    );
    for (k, v) in &resp.extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");

    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(&resp.body)?;
    }
    stream.flush()
}

fn require_bearer(
    headers: &HashMap<String, String>,
    peer_ip: IpAddr,
    state: &ServerState,
) -> Result<(), HttpResponse> {
    if state.is_rate_limited(peer_ip) {
        return Err(HttpResponse::rate_limited());
    }

    let provided = headers
        .get("authorization")
        .and_then(|raw| {
            let (scheme, token) = raw.split_once(' ')?;
            if scheme.eq_ignore_ascii_case("bearer") {
                Some(token.trim())
            } else {
                None
            }
        })
        .unwrap_or("");

    if !provided.is_empty() && constant_time_eq(provided.as_bytes(), state.token.as_bytes()) {
        return Ok(());
    }

    state.record_auth_failure(peer_ip);
    Err(HttpResponse::error(401, "unauthorized"))
}

fn route_request(
    stream: &mut TcpStream,
    req: &HttpRequestHead,
    leftover: &[u8],
    deadline: Instant,
    peer_ip: IpAddr,
    state: &ServerState,
) -> HttpResponse {
    let path = req.path.as_str();

    if path == "/" {
        if req.method != "GET" && req.method != "HEAD" {
            return HttpResponse::error(405, "method not allowed");
        }
        if let Some(ref web_dir) = state.web_dir {
            return serve_static_file(web_dir, "/index.html");
        }
        return HttpResponse::json(
            200,
            json!({
                "service": SERVICE_NAME,
                "version": SERVICE_VERSION,
                "endpoints": [
                    "GET /api/health",
                    "POST /api/backups",
                    "GET /api/backups",
                    "GET /api/backups/latest",
                    "GET /api/backups/{rev}",
                    "POST /api/backups/{rev}/promote",
                    "GET /api/ics/{ics_token}/day0.ics"
                ]
            }),
        );
    }

    if path == "/api/health" {
        if req.method != "GET" && req.method != "HEAD" {
            return HttpResponse::error(405, "method not allowed");
        }
        let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
        return HttpResponse::json(
            200,
            json!({
                "ok": true,
                "service": SERVICE_NAME,
                "version": SERVICE_VERSION,
                "head_rev": store.head_rev(),
                "revisions": store.revision_count(),
            }),
        );
    }

    if path == "/api/backups" {
        if let Err(resp) = require_bearer(&req.headers, peer_ip, state) {
            return resp;
        }
        return match req.method.as_str() {
            "POST" => {
                let expected_head_rev = match req
                    .headers
                    .get("x-expected-head-rev")
                    .map(|v| v.trim())
                    .filter(|v| !v.is_empty())
                {
                    Some(v) => match v.parse::<u64>() {
                        Ok(rev) => Some(rev),
                        Err(_) => {
                            return HttpResponse::error(400, "invalid X-Expected-Head-Rev header");
                        }
                    },
                    None => None,
                };
                let body = match read_http_body(stream, leftover, req.content_length, deadline) {
                    Ok(b) => b,
                    Err(resp) => return resp,
                };
                let raw = match std::str::from_utf8(&body) {
                    Ok(s) => s,
                    Err(_) => return HttpResponse::error(400, "request body must be valid UTF-8"),
                };
                let env = match parse_and_verify_backup(raw) {
                    Ok(env) => env,
                    Err(msg) => return store_error_response(StoreError::InvalidPayload(msg)),
                };
                let mut store = state.store.lock().unwrap_or_else(|e| e.into_inner());
                match store.save_backup_verified(raw, env, expected_head_rev) {
                    Ok(saved) => {
                        let mut body = json!({
                            "ok": true,
                            "rev": saved.rev,
                            "checksum": saved.checksum,
                            "events_count": saved.events_count,
                            "todos_count": saved.todos_count,
                            "exported_at": saved.exported_at,
                        });
                        if let Some(st_cs) = saved.screen_time_checksum {
                            body["screen_time_checksum"] = json!(st_cs);
                        }
                        HttpResponse::json(201, body)
                    }
                    Err(err) => store_error_response(err),
                }
            }
            "GET" => {
                let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
                let (head_rev, revisions) = store.list_revisions();
                HttpResponse::json(
                    200,
                    json!({
                        "head_rev": head_rev,
                        "revisions": revisions,
                    }),
                )
            }
            _ => HttpResponse::error(405, "method not allowed"),
        };
    }

    if path == "/api/backups/latest" {
        if let Err(resp) = require_bearer(&req.headers, peer_ip, state) {
            return resp;
        }
        if req.method != "GET" {
            return HttpResponse::error(405, "method not allowed");
        }
        let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
        return match store.get_latest_raw() {
            Ok(Some(raw)) => HttpResponse::raw_json(200, raw),
            Ok(None) => HttpResponse::error(404, "no backups stored"),
            Err(err) => store_error_response(err),
        };
    }

    if let Some(rest) = path.strip_prefix("/api/backups/") {
        if let Some(rev_str) = rest.strip_suffix("/promote") {
            if let Err(resp) = require_bearer(&req.headers, peer_ip, state) {
                return resp;
            }
            if req.method != "POST" {
                return HttpResponse::error(405, "method not allowed");
            }
            let Ok(rev) = rev_str.parse::<u64>() else {
                return HttpResponse::error(404, "revision not found");
            };
            let mut store = state.store.lock().unwrap_or_else(|e| e.into_inner());
            return match store.promote_revision(rev) {
                Ok(Some(head_rev)) => HttpResponse::json(
                    200,
                    json!({
                        "ok": true,
                        "head_rev": head_rev,
                    }),
                ),
                Ok(None) => HttpResponse::error(404, "revision not found"),
                Err(err) => store_error_response(err),
            };
        }

        if !rest.contains('/') {
            if let Err(resp) = require_bearer(&req.headers, peer_ip, state) {
                return resp;
            }
            if req.method != "GET" {
                return HttpResponse::error(405, "method not allowed");
            }
            let Ok(rev) = rest.parse::<u64>() else {
                return HttpResponse::error(404, "revision not found");
            };
            let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
            return match store.get_revision_raw(rev) {
                Ok(Some(raw)) => HttpResponse::raw_json(200, raw),
                Ok(None) => HttpResponse::error(404, "revision not found"),
                Err(err) => store_error_response(err),
            };
        }
    }

    if let Some(rest) = path.strip_prefix("/api/ics/")
        && let Some(provided_token) = rest.strip_suffix("/day0.ics")
        && !provided_token.contains('/')
    {
        if req.method != "GET" {
            return HttpResponse::error(405, "method not allowed");
        }
        if state.is_rate_limited(peer_ip) {
            return HttpResponse::rate_limited();
        }
        if provided_token.is_empty()
            || !constant_time_eq(provided_token.as_bytes(), state.ics_token.as_bytes())
        {
            state.record_auth_failure(peer_ip);
            return HttpResponse::error(401, "unauthorized");
        }
        let store = state.store.lock().unwrap_or_else(|e| e.into_inner());
        return match store.export_head_ics() {
            Ok(ics) => HttpResponse {
                status: 200,
                reason: "OK",
                content_type: "text/calendar; charset=utf-8",
                extra_headers: vec![(
                    "Content-Disposition",
                    "inline; filename=\"day0.ics\"".to_string(),
                )],
                body: ics.into_bytes(),
            },
            Err(err) => store_error_response(err),
        };
    }

    if !path.starts_with("/api/")
        && let Some(ref web_dir) = state.web_dir
    {
        if req.method != "GET" {
            return HttpResponse::error(405, "method not allowed");
        }
        return serve_static_file(web_dir, path);
    }

    HttpResponse::error(404, "not found")
}

fn serve_static_file(canonical_root: &Path, raw_path: &str) -> HttpResponse {
    let Some(decoded) = percent_decode(raw_path) else {
        return HttpResponse::error(400, "invalid path encoding");
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return HttpResponse::error(403, "forbidden");
    }

    let trimmed = decoded.trim_start_matches('/');
    let rel = Path::new(trimmed);
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return HttpResponse::error(403, "forbidden");
            }
            Component::CurDir => {}
        }
    }

    let candidate = canonical_root.join(rel);
    let canon = match fs::canonicalize(&candidate) {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return HttpResponse::error(404, "not found");
        }
        Err(_) => return HttpResponse::error(403, "forbidden"),
    };

    if !canon.starts_with(canonical_root) {
        return HttpResponse::error(403, "forbidden");
    }
    if !canon.is_file() {
        return HttpResponse::error(404, "not found");
    }

    let body = match fs::read(&canon) {
        Ok(b) => b,
        Err(_) => return HttpResponse::error(500, "failed reading static file"),
    };

    HttpResponse {
        status: 200,
        reason: "OK",
        content_type: mime_type_for(&canon),
        extra_headers: Vec::new(),
        body,
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn mime_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("json") => "application/json; charset=utf-8",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use day0_core::backup::{build_backup_envelope, serialize_backup_envelope};
    use day0_core::model::{AppPrefs, CalendarColor, CalendarEvent, PrepKind, Recurrence};
    use std::net::SocketAddr;
    use uuid::Uuid;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("day0-server-test-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn make_backup(title: &str) -> String {
        let ev = CalendarEvent {
            id: format!("ev-{title}"),
            title: title.to_string(),
            notes: "test note".to_string(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            all_day: false,
            start_min: 10 * 60,
            end_min: 11 * 60,
            color: CalendarColor::Sky,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let env = build_backup_envelope(&[ev], &[], &AppPrefs::default(), "TestPC").unwrap();
        serialize_backup_envelope(&env).unwrap()
    }

    struct RawResp {
        status: u16,
        headers: HashMap<String, String>,
        body: String,
    }

    fn spawn_test_server(state: Arc<ServerState>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let _ = serve_listener(listener, state);
        });
        addr
    }

    fn send_http(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> RawResp {
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty() {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("Connection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        if !body.is_empty() {
            // Split body into two writes to verify partial TCP read handling
            let mid = body.len() / 2;
            stream.write_all(&body.as_bytes()[..mid]).unwrap();
            stream.flush().unwrap();
            stream.write_all(&body.as_bytes()[mid..]).unwrap();
        }
        stream.flush().unwrap();

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let sep = find_header_end(&raw).expect("valid HTTP response");
        let head = std::str::from_utf8(&raw[..sep]).unwrap();
        let body_str = String::from_utf8_lossy(&raw[sep + 4..]).to_string();

        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap();
        let status = status_line.split_whitespace().nth(1).unwrap().parse::<u16>().unwrap();
        let mut resp_headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                resp_headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        RawResp {
            status,
            headers: resp_headers,
            body: body_str,
        }
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secreu"));
        assert!(!constant_time_eq(b"secret", b"secret2"));
        assert!(!constant_time_eq(b"", b"a"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn auth_and_rate_limit_enforced() {
        let dir = TempDir::new("ratelimit");
        let store = BackupStore::open(dir.path.clone()).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "good-token".to_string(),
            "good-ics".to_string(),
            None,
        ));
        let addr = spawn_test_server(state);

        // Missing auth -> 401
        let r = send_http(addr, "GET", "/api/backups", &[], "");
        assert_eq!(r.status, 401);
        assert_eq!(r.headers.get("x-content-type-options").map(String::as_str), Some("nosniff"));
        assert_eq!(r.headers.get("x-frame-options").map(String::as_str), Some("DENY"));
        assert_eq!(r.headers.get("cache-control").map(String::as_str), Some("no-store"));

        // Exhaust 10 failures (1 already done above, do 9 more)
        for _ in 0..9 {
            let r = send_http(addr, "GET", "/api/backups", &[("Authorization", "Bearer wrong")], "");
            assert_eq!(r.status, 401);
        }

        // 11th request (even with valid token!) -> 429
        let r = send_http(addr, "GET", "/api/backups", &[("Authorization", "Bearer good-token")], "");
        assert_eq!(r.status, 429);
        assert_eq!(r.headers.get("retry-after").map(String::as_str), Some("300"));
    }

    #[test]
    fn backup_lifecycle_promote_and_ics_feed() {
        let dir = TempDir::new("lifecycle");
        let store = BackupStore::open(dir.path.clone()).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "tok-123".to_string(),
            "ics-456".to_string(),
            None,
        ));
        let addr = spawn_test_server(state);
        let auth = [("Authorization", "Bearer tok-123")];

        // Health without auth
        let h = send_http(addr, "GET", "/api/health", &[], "");
        assert_eq!(h.status, 200);
        let hj: serde_json::Value = serde_json::from_str(&h.body).unwrap();
        assert_eq!(hj["ok"], true);
        assert!(hj["head_rev"].is_null());

        // Root returns service JSON when web_dir unset
        let root = send_http(addr, "GET", "/", &[], "");
        assert_eq!(root.status, 200);
        let rj: serde_json::Value = serde_json::from_str(&root.body).unwrap();
        assert_eq!(rj["service"], "day0-server");

        // Empty ICS before any uploads is still valid VCALENDAR
        let empty_ics = send_http(addr, "GET", "/api/ics/ics-456/day0.ics", &[], "");
        assert_eq!(empty_ics.status, 200);
        assert!(empty_ics.body.contains("BEGIN:VCALENDAR"));
        assert!(empty_ics.body.contains("END:VCALENDAR"));

        // Wrong ICS token -> 401
        let bad_ics = send_http(addr, "GET", "/api/ics/wrong/day0.ics", &[], "");
        assert_eq!(bad_ics.status, 401);

        // Upload valid backup rev 1
        let b1 = make_backup("Rev One Meeting");
        let u1 = send_http(addr, "POST", "/api/backups", &auth, &b1);
        assert_eq!(u1.status, 201);
        let u1j: serde_json::Value = serde_json::from_str(&u1.body).unwrap();
        assert_eq!(u1j["ok"], true);
        assert_eq!(u1j["rev"], 1);
        assert_eq!(u1j["events_count"], 1);

        // Upload tampered backup -> 400
        let tampered = b1.replace("Rev One Meeting", "Hacked Meeting");
        let ubad = send_http(addr, "POST", "/api/backups", &auth, &tampered);
        assert_eq!(ubad.status, 400);

        // Upload valid backup rev 2
        let b2 = make_backup("Rev Two Meeting");
        let u2 = send_http(addr, "POST", "/api/backups", &auth, &b2);
        assert_eq!(u2.status, 201);
        let u2j: serde_json::Value = serde_json::from_str(&u2.body).unwrap();
        assert_eq!(u2j["rev"], 2);

        // List revisions newest-first
        let list = send_http(addr, "GET", "/api/backups", &auth, "");
        assert_eq!(list.status, 200);
        let lj: serde_json::Value = serde_json::from_str(&list.body).unwrap();
        assert_eq!(lj["head_rev"], 2);
        assert_eq!(lj["revisions"][0]["rev"], 2);
        assert_eq!(lj["revisions"][1]["rev"], 1);

        // Latest returns rev 2
        let latest = send_http(addr, "GET", "/api/backups/latest", &auth, "");
        assert_eq!(latest.status, 200);
        assert!(latest.body.contains("Rev Two Meeting"));

        // Fetch specific rev 1
        let r1 = send_http(addr, "GET", "/api/backups/1", &auth, "");
        assert_eq!(r1.status, 200);
        assert!(r1.body.contains("Rev One Meeting"));

        // ICS feed contains rev 2 event title
        let ics = send_http(addr, "GET", "/api/ics/ics-456/day0.ics", &[], "");
        assert_eq!(ics.status, 200);
        assert!(ics.headers.get("content-type").unwrap().contains("text/calendar"));
        assert!(ics.body.contains("BEGIN:VCALENDAR"));
        assert!(ics.body.contains("Rev Two Meeting"));

        // Promote rev 1 -> latest & ICS switch to rev 1
        let prom = send_http(addr, "POST", "/api/backups/1/promote", &auth, "");
        assert_eq!(prom.status, 200);
        let pj: serde_json::Value = serde_json::from_str(&prom.body).unwrap();
        assert_eq!(pj["head_rev"], 1);

        let latest_after = send_http(addr, "GET", "/api/backups/latest", &auth, "");
        assert_eq!(latest_after.status, 200);
        assert!(latest_after.body.contains("Rev One Meeting"));

        let ics_after = send_http(addr, "GET", "/api/ics/ics-456/day0.ics", &[], "");
        assert_eq!(ics_after.status, 200);
        assert!(ics_after.body.contains("Rev One Meeting"));
    }

    #[test]
    fn web_dir_serves_static_and_blocks_traversal() {
        let dir = TempDir::new("webdir");
        let data_dir = dir.path.join("data");
        let web_dir = dir.path.join("web");
        fs::create_dir_all(&web_dir).unwrap();
        fs::write(web_dir.join("index.html"), "<h1>Day0</h1>").unwrap();
        fs::write(dir.path.join("secret.txt"), "top-secret").unwrap();

        let store = BackupStore::open(data_dir).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "tok".to_string(),
            "ics".to_string(),
            Some(web_dir),
        ));
        let addr = spawn_test_server(state);

        let index = send_http(addr, "GET", "/", &[], "");
        assert_eq!(index.status, 200);
        assert_eq!(index.body, "<h1>Day0</h1>");
        assert!(index.headers.get("content-type").unwrap().contains("text/html"));

        let t1 = send_http(addr, "GET", "/../../etc/passwd", &[], "");
        assert!(t1.status == 403 || t1.status == 404);

        let t2 = send_http(addr, "GET", "/%2e%2e/secret.txt", &[], "");
        assert!(t2.status == 403 || t2.status == 404);

        let missing = send_http(addr, "GET", "/missing.js", &[], "");
        assert_eq!(missing.status, 404);
    }

    #[test]
    fn secrets_persist_across_restarts() {
        let dir = TempDir::new("secrets");
        let s1 = crate::store::resolve_secrets(dir.path.as_path(), None, None).unwrap();
        assert!(s1.token_generated);
        assert!(s1.ics_token_generated);
        assert_eq!(s1.token.len(), 64);
        assert_eq!(s1.ics_token.len(), 64);
        assert_ne!(s1.token, s1.ics_token);

        let s2 = crate::store::resolve_secrets(dir.path.as_path(), None, None).unwrap();
        assert!(!s2.token_generated);
        assert!(!s2.ics_token_generated);
        assert_eq!(s1.token, s2.token);
        assert_eq!(s1.ics_token, s2.ics_token);
    }

    #[test]
    fn dedup_head_health_chunked_rejection_and_proxy_ip() {
        let dir = TempDir::new("edge");
        let store = BackupStore::open(dir.path.clone()).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "tok-edge".to_string(),
            "ics-edge".to_string(),
            None,
        ));
        let addr = spawn_test_server(state);
        let auth = [("Authorization", "Bearer tok-edge")];

        // HEAD /api/health returns 200 with empty body
        let head = send_http(addr, "HEAD", "/api/health", &[], "");
        assert_eq!(head.status, 200);
        assert!(head.body.is_empty());

        // Transfer-Encoding: chunked is rejected cleanly with 411
        let chunked = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-edge"), ("Transfer-Encoding", "chunked")],
            "",
        );
        assert_eq!(chunked.status, 411);

        // Identical checksum uploads reuse head_rev instead of bloating history
        let payload = make_backup("Same Meeting");
        let u1 = send_http(addr, "POST", "/api/backups", &auth, &payload);
        assert_eq!(u1.status, 201);
        let u2 = send_http(addr, "POST", "/api/backups", &auth, &payload);
        assert_eq!(u2.status, 201);
        let j1: serde_json::Value = serde_json::from_str(&u1.body).unwrap();
        let j2: serde_json::Value = serde_json::from_str(&u2.body).unwrap();
        assert_eq!(j1["rev"], 1);
        assert_eq!(j2["rev"], 1);

        let list = send_http(addr, "GET", "/api/backups", &auth, "");
        let lj: serde_json::Value = serde_json::from_str(&list.body).unwrap();
        assert_eq!(lj["revisions"].as_array().unwrap().len(), 1);

        // Behind loopback proxy, bad X-Real-IP rate limit does not block another X-Real-IP
        for _ in 0..RATE_LIMIT_MAX_FAILURES {
            let r = send_http(
                addr,
                "GET",
                "/api/backups",
                &[("Authorization", "Bearer bad"), ("X-Real-IP", "203.0.113.10")],
                "",
            );
            assert_eq!(r.status, 401);
        }
        let blocked = send_http(
            addr,
            "GET",
            "/api/backups",
            &[("Authorization", "Bearer tok-edge"), ("X-Real-IP", "203.0.113.10")],
            "",
        );
        assert_eq!(blocked.status, 429);
        let other_ok = send_http(
            addr,
            "GET",
            "/api/backups",
            &[("Authorization", "Bearer tok-edge"), ("X-Real-IP", "203.0.113.11")],
            "",
        );
        assert_eq!(other_ok.status, 200);
    }

    fn make_backup_with_screen_time(title: &str, active_sec: u32, window_title: &str) -> String {
        use day0_core::backup::build_backup_envelope_with_screen_time;
        use day0_core::screen_time_sync::{
            ScreenTimeSyncSnapshot, SyncAppEntry, SyncBlock, SyncBlockApp, SyncCategoryEntry,
            SyncDayDetail, SyncDaySummary, SyncMoment, SyncThreadEntry,
        };

        let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let ev = CalendarEvent {
            id: format!("ev-{title}"),
            title: title.to_string(),
            notes: "test note".to_string(),
            start_date: day,
            end_date: day,
            all_day: false,
            start_min: 10 * 60,
            end_min: 11 * 60,
            color: CalendarColor::Sky,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let st = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-24T12:00:00+08:00".into(),
            source_device: "DesktopPC".into(),
            categories: vec![SyncCategoryEntry {
                id: "development".into(),
                name: "开发编程".into(),
                color: 0x4C7DF0,
            }],
            apps: vec![SyncAppEntry {
                exe: "code.exe".into(),
                name: "VS Code".into(),
                cat: 0,
                browser: false,
            }],
            threads: vec![SyncThreadEntry {
                key: "repo:secret-screen-time".into(),
                name: "SecretScreenTimeThread".into(),
                cat: 0,
                color_idx: 0,
                domain: Some("private.internal.local".into()),
            }],
            summaries: vec![SyncDaySummary {
                d: day,
                sec: active_sec,
                cats: vec![(0, active_sec)],
            }],
            days: vec![SyncDayDetail {
                d: day,
                sec: active_sec,
                first_m: Some(600),
                last_m: Some(630),
                cats: vec![(0, active_sec)],
                gaps: vec![],
                blocks: vec![SyncBlock {
                    s: 600,
                    e: 630,
                    cat: 0,
                    sec: active_sec,
                    cats: vec![(0, active_sec)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: active_sec,
                        doms: vec![],
                        title: Some(window_title.to_string()),
                    }],
                    title: Some(window_title.to_string()),
                }],
                moments: vec![SyncMoment {
                    th: 0,
                    app: 0,
                    s: 6000,
                    e: 6300,
                    sec: active_sec,
                    n: 1,
                    t: Some(window_title.to_string()),
                }],
            }],
        };
        let env = build_backup_envelope_with_screen_time(
            &[ev],
            &[],
            &AppPrefs::default(),
            "DesktopPC",
            Some(st),
        )
        .unwrap();
        serialize_backup_envelope(&env).unwrap()
    }

    #[test]
    fn screen_time_dedup_expected_head_rev_and_ics_isolation() {
        let dir = TempDir::new("st_lock_ics");
        let store = BackupStore::open(dir.path.clone()).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "tok-st".to_string(),
            "ics-st".to_string(),
            None,
        ));
        let addr = spawn_test_server(state);
        let auth = [("Authorization", "Bearer tok-st")];

        // 1. Initial upload with X-Expected-Head-Rev: 0 succeeds (empty store has head_rev 0)
        let plain = make_backup("Shared Calendar Event");
        let r1 = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "0")],
            &plain,
        );
        assert_eq!(r1.status, 201);
        let j1: serde_json::Value = serde_json::from_str(&r1.body).unwrap();
        assert_eq!(j1["rev"], 1);
        assert!(j1.get("screen_time_checksum").is_none());

        // 2. Invalid X-Expected-Head-Rev returns 400
        let bad_hdr = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "not-a-num")],
            &plain,
        );
        assert_eq!(bad_hdr.status, 400);

        // 3. Same calendar event + new screen_time payload MUST advance rev (NOT deduped!)
        let st_v1 = make_backup_with_screen_time("Shared Calendar Event", 1800, "secret-window-v1");
        let r2 = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "1")],
            &st_v1,
        );
        assert_eq!(r2.status, 201);
        let j2: serde_json::Value = serde_json::from_str(&r2.body).unwrap();
        assert_eq!(j2["rev"], 2);
        let st_cs1 = j2["screen_time_checksum"].as_str().expect("screen_time_checksum present");
        assert_eq!(st_cs1.len(), 64);

        // 4. Identical calendar + identical screen_time IS deduped (stays rev 2)
        let r2_dup = send_http(addr, "POST", "/api/backups", &auth, &st_v1);
        assert_eq!(r2_dup.status, 201);
        let j2_dup: serde_json::Value = serde_json::from_str(&r2_dup.body).unwrap();
        assert_eq!(j2_dup["rev"], 2);
        assert_eq!(j2_dup["screen_time_checksum"], st_cs1);

        // 5. Same calendar + updated screen_time advances to rev 3
        let st_v2 = make_backup_with_screen_time("Shared Calendar Event", 2400, "secret-window-v2");
        let r3 = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "2")],
            &st_v2,
        );
        assert_eq!(r3.status, 201);
        let j3: serde_json::Value = serde_json::from_str(&r3.body).unwrap();
        assert_eq!(j3["rev"], 3);
        let st_cs2 = j3["screen_time_checksum"].as_str().expect("screen_time_checksum present");
        assert_ne!(st_cs1, st_cs2);

        // 6. Stale X-Expected-Head-Rev returns 409 Conflict with actual head_rev and does NOT overwrite
        let conflict_payload = make_backup("Should Not Overwrite");
        let r_conflict = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "1")],
            &conflict_payload,
        );
        assert_eq!(r_conflict.status, 409);
        let jc: serde_json::Value = serde_json::from_str(&r_conflict.body).unwrap();
        assert_eq!(jc["error"], "head_rev conflict");
        assert_eq!(jc["head_rev"], 3);

        // Verify store head_rev is still 3 with st_v2 intact
        let list = send_http(addr, "GET", "/api/backups", &auth, "");
        let lj: serde_json::Value = serde_json::from_str(&list.body).unwrap();
        assert_eq!(lj["head_rev"], 3);
        assert_eq!(lj["revisions"][0]["rev"], 3);
        assert_eq!(lj["revisions"][0]["screen_time_checksum"], st_cs2);

        let latest = send_http(addr, "GET", "/api/backups/latest", &auth, "");
        assert_eq!(latest.status, 200);
        assert!(latest.body.contains("secret-window-v2"));
        assert!(!latest.body.contains("Should Not Overwrite"));

        // 7. Matching X-Expected-Head-Rev: 3 succeeds with 201 and advances to rev 4
        let r4 = send_http(
            addr,
            "POST",
            "/api/backups",
            &[("Authorization", "Bearer tok-st"), ("X-Expected-Head-Rev", "3")],
            &conflict_payload,
        );
        assert_eq!(r4.status, 201);
        let j4: serde_json::Value = serde_json::from_str(&r4.body).unwrap();
        assert_eq!(j4["rev"], 4);

        // 8. Promote back to rev 3 (which carries screen_time) and verify ICS feed NEVER leaks screen time
        let prom = send_http(addr, "POST", "/api/backups/3/promote", &auth, "");
        assert_eq!(prom.status, 200);
        let ics = send_http(addr, "GET", "/api/ics/ics-st/day0.ics", &[], "");
        assert_eq!(ics.status, 200);
        assert!(ics.body.contains("BEGIN:VCALENDAR"));
        assert!(ics.body.contains("Shared Calendar Event"));
        assert!(!ics.body.contains("secret-window-v2"));
        assert!(!ics.body.contains("SecretScreenTimeThread"));
        assert!(!ics.body.contains("private.internal.local"));
        assert!(!ics.body.contains("VS Code"));
    }

    #[test]
    fn resolve_client_ip_prefers_rightmost_xff_and_ignores_spoofing() {
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        let public_peer: IpAddr = "198.51.100.9".parse().unwrap();

        let mut hdrs = HashMap::new();
        hdrs.insert(
            "x-forwarded-for".to_string(),
            "1.2.3.4, 198.51.100.7, 203.0.113.42".to_string(),
        );
        hdrs.insert("x-real-ip".to_string(), "198.51.100.88".to_string());
        // Behind loopback proxy, rightmost XFF wins over spoofed leftmost XFF and X-Real-IP
        assert_eq!(
            resolve_client_ip(loopback, &hdrs),
            "203.0.113.42".parse::<IpAddr>().unwrap()
        );
        // Non-loopback peer ignores proxy headers completely
        assert_eq!(resolve_client_ip(public_peer, &hdrs), public_peer);

        // Invalid XFF falls back to X-Real-IP
        hdrs.insert("x-forwarded-for".to_string(), "not-an-ip, ???".to_string());
        assert_eq!(
            resolve_client_ip(loopback, &hdrs),
            "198.51.100.88".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn rate_limiter_enforces_hard_cap_and_evicts_oldest() {
        let mut rl = RateLimiter::new();
        let t0 = Instant::now();
        for i in 0..(MAX_TRACKED_IPS + 50) {
            let ip = IpAddr::from([
                10,
                ((i >> 16) & 0xff) as u8,
                ((i >> 8) & 0xff) as u8,
                (i & 0xff) as u8,
            ]);
            rl.record_failure(ip, t0 + Duration::from_millis(i as u64));
        }
        assert!(rl.failures.len() <= MAX_TRACKED_IPS);
        let oldest = IpAddr::from([10, 0, 0, 0]);
        assert!(!rl.failures.contains_key(&oldest));
        let newest_idx = MAX_TRACKED_IPS + 49;
        let newest = IpAddr::from([
            10,
            ((newest_idx >> 16) & 0xff) as u8,
            ((newest_idx >> 8) & 0xff) as u8,
            (newest_idx & 0xff) as u8,
        ]);
        assert!(rl.failures.contains_key(&newest));
    }

    #[test]
    fn pre_body_auth_rejects_large_unauthenticated_and_rate_limited_uploads_immediately() {
        let dir = TempDir::new("prebody_auth");
        let store = BackupStore::open(dir.path.clone()).unwrap();
        let state = Arc::new(ServerState::new(
            store,
            "secret-tok".to_string(),
            "ics-tok".to_string(),
            None,
        ));
        let addr = spawn_test_server(state);

        let send_headers_only = |auth_hdr: &str| -> u16 {
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let req = format!(
                "POST /api/backups HTTP/1.1\r\n\
                 Host: 127.0.0.1\r\n\
                 Authorization: {auth_hdr}\r\n\
                 Content-Length: 10485760\r\n\
                 Connection: close\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).unwrap();
            stream.flush().unwrap();
            let mut raw = Vec::new();
            stream.read_to_end(&mut raw).unwrap();
            let sep = find_header_end(&raw).expect("valid HTTP response");
            let head = std::str::from_utf8(&raw[..sep]).unwrap();
            head.lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<u16>()
                .unwrap()
        };

        // 10 unauthenticated uploads advertising 10 MB body (sending 0 body bytes) -> immediate 401
        for _ in 0..RATE_LIMIT_MAX_FAILURES {
            assert_eq!(send_headers_only("Bearer wrong"), 401);
        }
        // Once rate-limited, even valid token with 10 MB body gets immediate 429 before body read
        assert_eq!(send_headers_only("Bearer secret-tok"), 429);

        // Expired deadline helper returns 408 immediately
        let err = remaining_before_deadline(Instant::now()).unwrap_err();
        assert_eq!(err.status, 408);
    }
}
