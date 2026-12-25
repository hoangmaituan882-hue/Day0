use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration as StdDuration, Instant};

use chrono::{Duration, Local, NaiveDate};

use day0_core::google_cal::{
    GoogleCalendarConfig, event_to_gcal_payload, export_events_to_ics, is_ics_complete,
    parse_gcal_event_id, parse_gcal_events_list, parse_gcal_primary_email, parse_ics_events,
    parse_oauth_token_response,
};
use day0_core::model::CalendarEvent;
use day0_core::storage::db_file_path;

/// 谷歌日历与 iCal 订阅运行时同步状态（未配置或未启用时零网络请求、零后台开销）。
#[derive(Default)]
pub struct GoogleSyncRuntime {
    pub syncing: bool,
    pub oauth_waiting: bool,
    pub last_synced_at: Option<Instant>,
    pub last_sync_summary: Option<String>,
    pub error: Option<String>,
    pub oauth_cancel_flag: Option<Arc<AtomicBool>>,
    pub oauth_gen: u64,
    pub sync_gen: u64,
    pub account_gen: u64,
}

impl GoogleSyncRuntime {
    /// 自动轮询间隔：10 分钟，仅在存在有效同步源且当前空闲时触发。
    pub fn needs_auto_sync(&self, cfg: &GoogleCalendarConfig) -> bool {
        if self.syncing || self.oauth_waiting || !cfg.has_any_sync_source() {
            return false;
        }
        match self.last_synced_at {
            None => true,
            Some(at) => at.elapsed().as_secs() >= 10 * 60,
        }
    }
}

pub struct OAuthResult {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: i64,
    pub account_email: String,
}

pub struct PullSyncResult {
    pub updated_token: Option<(String, i64)>,
    pub updated_refresh_token: Option<String>,
    pub gcal_source: Option<String>,
    pub gcal_events: Vec<CalendarEvent>,
    pub gcal_complete: bool,
    pub window_range: (NaiveDate, NaiveDate),
    pub ics_results: Vec<(String, Vec<CalendarEvent>)>,
    pub errors: Vec<String>,
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 打开系统默认浏览器访问授权 URL（Windows 使用 `ShellExecuteW`，避免 `cmd /C` 转义 `&` 或闪黑框）。
pub fn open_browser_url(url: &str) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::ptr::null;

        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }

        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), null(), null(), 1);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = url;
    }
}

/// 执行本地回环 OAuth 2.0 授权流程（后台线程执行，支持用户随时取消）。
pub fn run_google_oauth_loopback(
    client_id: &str,
    client_secret: &str,
    cancel: Arc<AtomicBool>,
) -> Result<OAuthResult, String> {
    let cid = client_id.trim();
    let csec = client_secret.trim();
    if cid.is_empty() || csec.is_empty() {
        return Err("请先填写 Client ID 与 Client Secret".to_string());
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("无法启动本地授权回调服务: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取本地端口失败: {e}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置回调超时失败: {e}"))?;

    let state = uuid::Uuid::new_v4().simple().to_string();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let scope = "https://www.googleapis.com/auth/calendar";
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        percent_encode(cid),
        percent_encode(&redirect_uri),
        percent_encode(scope),
        percent_encode(&state),
    );

    open_browser_url(&auth_url);

    let deadline = Instant::now() + StdDuration::from_secs(180);
    let auth_code = loop {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消授权".to_string());
        }
        if Instant::now() > deadline {
            return Err("浏览器授权超时，请重试".to_string());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                // Windows 上 accept 的套接字会继承监听器的非阻塞模式，必须显式恢复阻塞后再设读超时
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(StdDuration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("");
                if !target.starts_with("/callback") {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                let mut code = None;
                let mut got_state = None;
                let mut oauth_err = None;
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        match k {
                            "code" => code = Some(percent_decode(v)),
                            "state" => got_state = Some(percent_decode(v)),
                            "error" => oauth_err = Some(percent_decode(v)),
                            _ => {}
                        }
                    }
                }
                let validated: Result<String, String> = if let Some(err) = oauth_err {
                    Err(format!("Google 拒绝授权: {err}"))
                } else if got_state.as_deref() != Some(state.as_str()) {
                    Err("授权校验 state 不匹配".to_string())
                } else if let Some(c) = code.filter(|c| !c.is_empty()) {
                    Ok(c)
                } else {
                    Err("未收到授权码".to_string())
                };

                match validated {
                    Ok(c) => {
                        let ok_html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Day0</title>\
                            <style>body{font-family:-apple-system,Segoe UI,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;background:#fafafa;color:#111;}\
                            .card{padding:28px 36px;border-radius:14px;background:#fff;box-shadow:0 8px 30px rgba(0,0,0,.08);text-align:center;}\
                            h2{margin:0 0 8px;font-size:18px;}p{margin:0;color:#666;font-size:13px;}</style></head>\
                            <body><div class=\"card\"><h2>Day0 已完成 Google 授权</h2><p>可以关闭此浏览器标签页并返回 Day0。</p></div></body></html>";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            ok_html.len(),
                            ok_html
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        break c;
                    }
                    Err(err_msg) => {
                        let err_html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Day0</title>\
                            <style>body{font-family:-apple-system,Segoe UI,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;background:#fafafa;color:#111;}\
                            .card{padding:28px 36px;border-radius:14px;background:#fff;box-shadow:0 8px 30px rgba(0,0,0,.08);text-align:center;}\
                            h2{margin:0 0 8px;font-size:18px;color:#c2410c;}p{margin:0;color:#666;font-size:13px;}</style></head>\
                            <body><div class=\"card\"><h2>Google 授权未完成</h2><p>请关闭此页面并返回 Day0 重试。</p></div></body></html>";
                        let resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            err_html.len(),
                            err_html
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        return Err(err_msg);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(StdDuration::from_millis(80));
            }
            Err(e) => return Err(format!("接收授权回调失败: {e}")),
        }
    };

    if cancel.load(Ordering::Acquire) {
        return Err("已取消授权".to_string());
    }

    let form_body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code",
        percent_encode(&auth_code),
        percent_encode(cid),
        percent_encode(csec),
        percent_encode(&redirect_uri),
    );
    let (status, body) = http_request(
        "POST",
        "https://oauth2.googleapis.com/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        Some(form_body.as_bytes()),
    )?;
    if !(200..300).contains(&status) {
        return Err(format!("换取令牌失败 (HTTP {status})"));
    }
    let tok = parse_oauth_token_response(&body)?;
    let expires_at = Local::now().timestamp() + tok.expires_in_secs.max(60);

    let account_email = fetch_primary_calendar_email(&tok.access_token)
        .unwrap_or_else(|_| "primary".to_string());

    Ok(OAuthResult {
        access_token: tok.access_token,
        refresh_token: tok.refresh_token,
        expires_at,
        account_email,
    })
}

fn fetch_primary_calendar_email(access_token: &str) -> Result<String, String> {
    let auth = format!("Bearer {access_token}");
    let (status, body) = http_request(
        "GET",
        "https://www.googleapis.com/calendar/v3/calendars/primary",
        &[("Authorization", auth.as_str())],
        None,
    )?;
    if !(200..300).contains(&status) {
        return Err(format!("读取主日历信息失败 (HTTP {status})"));
    }
    parse_gcal_primary_email(&body)
}

/// 若 access_token 即将过期，使用 refresh_token 自动刷新。
pub fn ensure_fresh_access_token(
    cfg: &GoogleCalendarConfig,
) -> Result<(String, Option<(String, i64)>), String> {
    let (token, refreshed) = refresh_access_token_ext(cfg, false)?;
    Ok((token, refreshed.map(|(at, _rt, exp)| (at, exp))))
}

fn refresh_access_token_ext(
    cfg: &GoogleCalendarConfig,
    force: bool,
) -> Result<(String, Option<(String, Option<String>, i64)>), String> {
    let now_ts = Local::now().timestamp();
    if !force && !cfg.access_token.trim().is_empty() && now_ts + 60 < cfg.token_expires_at {
        return Ok((cfg.access_token.clone(), None));
    }
    if cfg.refresh_token.trim().is_empty() {
        if !force && !cfg.access_token.trim().is_empty() {
            return Ok((cfg.access_token.clone(), None));
        }
        return Err("Google 授权已过期，请重新连接".to_string());
    }
    let cid = cfg.client_id.trim();
    let csec = cfg.client_secret.trim();
    if cid.is_empty() || csec.is_empty() {
        return Err("缺少 Client ID 或 Client Secret".to_string());
    }
    let form_body = format!(
        "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
        percent_encode(cid),
        percent_encode(csec),
        percent_encode(cfg.refresh_token.trim()),
    );
    let (status, body) = http_request(
        "POST",
        "https://oauth2.googleapis.com/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        Some(form_body.as_bytes()),
    )?;
    if !(200..300).contains(&status) {
        return Err(format!("刷新 Google 令牌失败 (HTTP {status})"));
    }
    let tok = parse_oauth_token_response(&body)?;
    let expires_at = Local::now().timestamp() + tok.expires_in_secs.max(60);
    Ok((
        tok.access_token.clone(),
        Some((tok.access_token, tok.refresh_token, expires_at)),
    ))
}

/// 执行全量拉取同步（OAuth 主日历 + 全部已启用的 `.ics` 订阅源）。
pub fn run_full_pull_sync(cfg: &GoogleCalendarConfig, today: NaiveDate) -> PullSyncResult {
    let window_range = (today - Duration::days(90), today + Duration::days(365));
    let mut out = PullSyncResult {
        updated_token: None,
        updated_refresh_token: None,
        gcal_source: None,
        gcal_events: Vec::new(),
        gcal_complete: false,
        window_range,
        ics_results: Vec::new(),
        errors: Vec::new(),
    };

    // 1. Google Calendar OAuth 拉取
    if cfg.is_oauth_connected() {
        match refresh_access_token_ext(cfg, false) {
            Ok((mut token, refreshed)) => {
                let did_force_refresh = refreshed.is_some();
                if let Some((at, rt, exp)) = refreshed {
                    out.updated_token = Some((at, exp));
                    if rt.is_some() {
                        out.updated_refresh_token = rt;
                    }
                }
                let cal_id = if cfg.calendar_id.trim().is_empty() {
                    "primary"
                } else {
                    cfg.calendar_id.trim()
                };
                let source_key = format!("gcal:{cal_id}");
                let mut result =
                    pull_gcal_events(&token, cal_id, &source_key, window_range.0, window_range.1);
                if matches!(&result, Err(e) if e.contains("HTTP 401")) && !did_force_refresh {
                    if let Ok((new_tok, Some((at, rt, exp)))) = refresh_access_token_ext(cfg, true)
                    {
                        token = new_tok;
                        out.updated_token = Some((at, exp));
                        if rt.is_some() {
                            out.updated_refresh_token = rt;
                        }
                        result = pull_gcal_events(
                            &token,
                            cal_id,
                            &source_key,
                            window_range.0,
                            window_range.1,
                        );
                    }
                }
                match result {
                    Ok((events, complete)) => {
                        out.gcal_source = Some(source_key);
                        out.gcal_events = events;
                        out.gcal_complete = complete;
                    }
                    Err(e) => out.errors.push(e),
                }
            }
            Err(e) => out.errors.push(e),
        }
    }

    // 2. iCal (`.ics`) 订阅源拉取（互不阻塞）
    for feed in &cfg.ics_feeds {
        if !feed.enabled || feed.url.trim().is_empty() {
            continue;
        }
        let source_key = format!("ics:{}", feed.id);
        match http_request("GET", feed.url.trim(), &[], None) {
            Ok((status, body)) if (200..300).contains(&status) => {
                if !is_ics_complete(&body) {
                    out.errors.push(format!("{} (响应不完整)", feed.name));
                } else {
                    let events = parse_ics_events(&body, &feed.id, feed.color);
                    out.ics_results.push((source_key, events));
                }
            }
            Ok((status, _)) => {
                out.errors
                    .push(format!("{} (HTTP {status})", feed.name));
            }
            Err(e) => {
                out.errors.push(format!("{}: {e}", feed.name));
            }
        }
    }

    out
}

fn pull_gcal_events(
    access_token: &str,
    calendar_id: &str,
    source_key: &str,
    win_start: NaiveDate,
    win_end: NaiveDate,
) -> Result<(Vec<CalendarEvent>, bool), String> {
    let auth = format!("Bearer {access_token}");
    let time_min = format!("{}T00:00:00Z", win_start.format("%Y-%m-%d"));
    let time_max = format!("{}T23:59:59Z", win_end.format("%Y-%m-%d"));
    let cal_enc = percent_encode(calendar_id);

    let mut all_events = Vec::new();
    let mut page_token: Option<String> = None;

    for _ in 0..8 {
        let mut url = format!(
            "https://www.googleapis.com/calendar/v3/calendars/{cal_enc}/events?singleEvents=false&showDeleted=false&maxResults=250&timeMin={}&timeMax={}",
            percent_encode(&time_min),
            percent_encode(&time_max),
        );
        if let Some(pt) = page_token.as_deref() {
            url.push_str("&pageToken=");
            url.push_str(&percent_encode(pt));
        }
        let (status, body) = http_request(
            "GET",
            &url,
            &[("Authorization", auth.as_str())],
            None,
        )?;
        if !(200..300).contains(&status) {
            return Err(format!("拉取 Google 日历失败 (HTTP {status})"));
        }
        let mut batch = parse_gcal_events_list(&body, source_key)?;
        all_events.append(&mut batch.upserts);
        page_token = batch.next_page_token;
        if page_token.is_none() {
            break;
        }
    }

    let complete = page_token.is_none();
    Ok((all_events, complete))
}

/// 双向推送：将新建或修改的本地日程写入 Google 日历，返回远端 `event.id` 及可能刷新的令牌。
pub fn push_gcal_upsert(
    cfg: &GoogleCalendarConfig,
    ev: &CalendarEvent,
) -> Result<(String, Option<(String, i64)>), String> {
    let (mut token, mut refreshed) = ensure_fresh_access_token(cfg)?;
    let mut retried_401 = refreshed.is_some();
    let cal_id = if cfg.calendar_id.trim().is_empty() {
        "primary"
    } else {
        cfg.calendar_id.trim()
    };
    let cal_enc = percent_encode(cal_id);
    let payload = event_to_gcal_payload(ev).to_string();

    let is_gcal = ev
        .external_source
        .as_deref()
        .is_some_and(|s| s.starts_with("gcal:"));
    if is_gcal {
        if let Some(remote_id) = ev.external_id.as_deref().filter(|s| !s.is_empty()) {
            let url = format!(
                "https://www.googleapis.com/calendar/v3/calendars/{cal_enc}/events/{}",
                percent_encode(remote_id)
            );
            loop {
                let auth = format!("Bearer {token}");
                let headers = [
                    ("Authorization", auth.as_str()),
                    ("Content-Type", "application/json; charset=utf-8"),
                ];
                let (status, body) =
                    http_request("PATCH", &url, &headers, Some(payload.as_bytes()))?;
                if status == 401 && !retried_401 {
                    retried_401 = true;
                    if let Ok((new_tok, new_ref)) = refresh_access_token_ext(cfg, true) {
                        token = new_tok;
                        refreshed = new_ref.map(|(at, _rt, exp)| (at, exp));
                        continue;
                    }
                }
                if (200..300).contains(&status) {
                    let id = extract_json_id(&body).unwrap_or_else(|| remote_id.to_string());
                    return Ok((id, refreshed));
                }
                if status != 404 && status != 410 {
                    return Err(format!("更新 Google 日程失败 (HTTP {status})"));
                }
                break;
            }
        }
    }

    let url = format!("https://www.googleapis.com/calendar/v3/calendars/{cal_enc}/events");
    loop {
        let auth = format!("Bearer {token}");
        let headers = [
            ("Authorization", auth.as_str()),
            ("Content-Type", "application/json; charset=utf-8"),
        ];
        let (status, body) = http_request("POST", &url, &headers, Some(payload.as_bytes()))?;
        if status == 401 && !retried_401 {
            retried_401 = true;
            if let Ok((new_tok, new_ref)) = refresh_access_token_ext(cfg, true) {
                token = new_tok;
                refreshed = new_ref.map(|(at, _rt, exp)| (at, exp));
                continue;
            }
        }
        if !(200..300).contains(&status) {
            return Err(format!("推送 Google 日程失败 (HTTP {status})"));
        }
        let id = extract_json_id(&body).ok_or_else(|| "Google 未返回事件 ID".to_string())?;
        return Ok((id, refreshed));
    }
}

/// 双向推送：删除 Google 日历上对应的日程。
pub fn push_gcal_delete(
    cfg: &GoogleCalendarConfig,
    remote_id: &str,
) -> Result<Option<(String, i64)>, String> {
    let (mut token, mut refreshed) = ensure_fresh_access_token(cfg)?;
    let mut retried_401 = refreshed.is_some();
    let cal_id = if cfg.calendar_id.trim().is_empty() {
        "primary"
    } else {
        cfg.calendar_id.trim()
    };
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events/{}",
        percent_encode(cal_id),
        percent_encode(remote_id),
    );
    loop {
        let auth = format!("Bearer {token}");
        let (status, _) = http_request("DELETE", &url, &[("Authorization", auth.as_str())], None)?;
        if status == 401 && !retried_401 {
            retried_401 = true;
            if let Ok((new_tok, new_ref)) = refresh_access_token_ext(cfg, true) {
                token = new_tok;
                refreshed = new_ref.map(|(at, _rt, exp)| (at, exp));
                continue;
            }
        }
        if (200..300).contains(&status) || status == 404 || status == 410 {
            return Ok(refreshed);
        } else {
            return Err(format!("删除 Google 日程失败 (HTTP {status})"));
        }
    }
}

fn extract_json_id(body: &str) -> Option<String> {
    parse_gcal_event_id(body)
}

/// 将当前所有日程导出为标准 `.ics` 文件（优先保存至桌面，失败回退数据目录）并在资源管理器中定位。
pub fn export_calendar_to_ics_file(events: &[CalendarEvent]) -> Result<PathBuf, String> {
    let content = export_events_to_ics(events);
    let stamp = Local::now().format("%Y%m%d");
    let filename = format!("Day0-{stamp}.ics");
    let dir = std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Desktop"))
        .filter(|d| d.is_dir())
        .or_else(|| db_file_path().parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let path = dir.join(filename);
    std::fs::write(&path, content.as_bytes()).map_err(|e| format!("写入 .ics 文件失败: {e}"))?;
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    Ok(path)
}

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_url(raw: &str) -> Result<ParsedUrl, String> {
    let trimmed = raw.trim();
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("webcal://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("URL 须以 https://、http:// 或 webcal:// 开头".to_string());
    };
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path_and_query) = match rest.find(|c| c == '/' || c == '?') {
        Some(idx) if rest.as_bytes()[idx] == b'?' => (&rest[..idx], format!("/{}", &rest[idx..])),
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port_num) = p.parse::<u16>() {
            (h.to_string(), port_num)
        } else {
            (authority.to_string(), if https { 443 } else { 80 })
        }
    } else {
        (authority.to_string(), if https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("无效的 URL 主机名".to_string());
    }
    Ok(ParsedUrl {
        https,
        host,
        port,
        path_and_query,
    })
}

/// 基于 Windows 原生 `winhttp.dll` 的通用 HTTP/HTTPS 客户端（自动继承系统代理，零额外 crate 依赖）。
pub(crate) fn http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(u16, String), String> {
    let (status, _final_url, text) = http_request_with_redirects(method, url, headers, body)?;
    Ok((status, text))
}

/// 支持自定义 HTTP 方法（含 `PROPFIND`/`REPORT`/`PUT`/`DELETE`）与安全重定向追踪的 WinHTTP 客户端。
/// 重定向时手动携带原方法、请求体与认证头（仅限同域或 `*.icloud.com` HTTPS），避免自动跳转丢失 `Authorization`。
#[cfg(windows)]
pub(crate) fn http_request_with_redirects(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(u16, String, String), String> {
    let mut cur_url = url.trim().to_string();
    let orig_parsed = parse_url(&cur_url)?;
    let orig_host = orig_parsed.host.to_ascii_lowercase();
    let orig_https = orig_parsed.https;
    let mut cur_method = method.to_string();
    let mut cur_body: Option<&[u8]> = body;
    let mut strip_auth = false;

    for _ in 0..6 {
        let effective_headers: Vec<(&str, &str)> = if strip_auth {
            headers
                .iter()
                .copied()
                .filter(|(k, _)| !k.eq_ignore_ascii_case("authorization"))
                .collect()
        } else {
            headers.to_vec()
        };
        let (status, location, text) =
            http_request_once(&cur_method, &cur_url, &effective_headers, cur_body)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = location.filter(|s| !s.trim().is_empty()) {
                let next_url = resolve_redirect_url(&cur_url, loc.trim());
                let next_parsed = parse_url(&next_url)?;
                let next_host = next_parsed.host.to_ascii_lowercase();
                let same_trust = (next_host == orig_host && (!orig_https || next_parsed.https))
                    || (next_parsed.https && next_host.ends_with(".icloud.com"));
                if !same_trust {
                    // 跨域或 HTTPS->HTTP 降级重定向时永久剥离 Authorization，并继续安全跟踪多跳
                    strip_auth = true;
                }
                if status == 303
                    && !cur_method.eq_ignore_ascii_case("GET")
                    && !cur_method.eq_ignore_ascii_case("HEAD")
                {
                    cur_method = "GET".to_string();
                    cur_body = None;
                }
                cur_url = next_url;
                continue;
            }
        }
        return Ok((status, cur_url, text));
    }
    Err("重定向次数过多".to_string())
}

#[cfg(windows)]
fn resolve_redirect_url(base: &str, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_string();
    }
    if location.starts_with("//") {
        let scheme = if base.trim_start().to_ascii_lowercase().starts_with("http://") {
            "http:"
        } else {
            "https:"
        };
        return format!("{scheme}{location}");
    }
    let origin = day0_core::icloud_cal::extract_origin(base);
    if location.starts_with('/') {
        format!("{origin}{location}")
    } else {
        format!("{origin}/{location}")
    }
}

#[cfg(windows)]
fn http_request_once(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(u16, Option<String>, String), String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HInternet = *mut c_void;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_LOCATION: u32 = 33;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: u32,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSetTimeouts(
            h_internet: HInternet,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> i32;
        fn WinHttpSetOption(
            h_internet: HInternet,
            dw_option: u32,
            lp_buffer: *const c_void,
            dw_buffer_length: u32,
        ) -> i32;
        fn WinHttpConnect(
            h_session: HInternet,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            h_connect: HInternet,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSendRequest(
            h_request: HInternet,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *mut c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            h_request: HInternet,
            dw_info_level: u32,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut u32,
            lpdw_index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(h_request: HInternet, lpdw_number_of_bytes: *mut u32) -> i32;
        fn WinHttpReadData(
            h_request: HInternet,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> i32;
        fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
    }

    struct HandleGuard(HInternet);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let parsed = parse_url(url)?;
    let agent = to_wide("Day0/1.0");
    let host_w = to_wide(&parsed.host);
    let verb_w = to_wide(method);
    let path_w = to_wide(&parsed.path_and_query);

    let session_raw = unsafe {
        let h = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if h.is_null() {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        } else {
            h
        }
    };
    if session_raw.is_null() {
        return Err("初始化网络会话失败".to_string());
    }
    let session = HandleGuard(session_raw);

    unsafe {
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 20_000);
    }

    let connect_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
    if connect_raw.is_null() {
        return Err(format!("连接 {} 失败", parsed.host));
    }
    let connect = HandleGuard(connect_raw);

    let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
    let request_raw = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        )
    };
    if request_raw.is_null() {
        return Err("创建网络请求失败".to_string());
    }
    let request = HandleGuard(request_raw);

    let no_redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&no_redirect as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let header_str: String = headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    let headers_w = if header_str.is_empty() {
        None
    } else {
        Some(to_wide(&header_str))
    };
    let (hdr_ptr, hdr_len) = match &headers_w {
        Some(w) => (w.as_ptr(), (w.len().saturating_sub(1)) as u32),
        None => (null(), 0),
    };
    let (body_ptr, body_len) = match body {
        Some(b) if !b.is_empty() => (b.as_ptr() as *mut c_void, b.len() as u32),
        _ => (null_mut(), 0),
    };

    let sent = unsafe {
        WinHttpSendRequest(
            request.0, hdr_ptr, hdr_len, body_ptr, body_len, body_len, 0,
        )
    };
    if sent == 0 {
        return Err("网络请求发送失败（请检查网络或代理）".to_string());
    }

    let received = unsafe { WinHttpReceiveResponse(request.0, null_mut()) };
    if received == 0 {
        return Err("未收到服务器响应".to_string());
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast::<c_void>(),
            &mut status_size,
            null_mut(),
        );
    }

    let mut location: Option<String> = None;
    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let mut loc_buf = vec![0u16; 2048];
        let mut loc_bytes = (loc_buf.len() * 2) as u32;
        let ok_loc = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                loc_buf.as_mut_ptr().cast::<c_void>(),
                &mut loc_bytes,
                null_mut(),
            )
        };
        if ok_loc != 0 && loc_bytes > 0 {
            let char_len = (loc_bytes as usize / 2).min(loc_buf.len());
            let s = String::from_utf16_lossy(&loc_buf[..char_len])
                .trim_end_matches('\0')
                .to_string();
            if !s.is_empty() {
                location = Some(s);
            }
        }
    }

    let mut out = Vec::new();
    loop {
        let mut avail: u32 = 0;
        let ok = unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) };
        if ok == 0 {
            return Err("读取响应中断".to_string());
        }
        if avail == 0 {
            break;
        }
        let mut chunk = vec![0u8; avail as usize];
        let mut read: u32 = 0;
        let ok_read = unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast::<c_void>(),
                avail,
                &mut read,
            )
        };
        if ok_read == 0 {
            return Err("读取响应中断".to_string());
        }
        if read == 0 {
            break;
        }
        chunk.truncate(read as usize);
        out.extend_from_slice(&chunk);
    }

    Ok((
        status_code as u16,
        location,
        String::from_utf8_lossy(&out).into_owned(),
    ))
}

#[cfg(not(windows))]
pub(crate) fn http_request_with_redirects(
    _method: &str,
    _url: &str,
    _headers: &[(&str, &str)],
    _body: Option<&[u8]>,
) -> Result<(u16, String, String), String> {
    Err("当前平台暂不支持 WinHTTP".to_string())
}
