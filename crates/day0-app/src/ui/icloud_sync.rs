use std::time::Instant;

use chrono::{Duration, NaiveDate};

use day0_core::icloud_cal::{
    ICloudCalendarConfig, build_icloud_put_payload, extract_origin, icloud_source_tag,
    is_caldav_multistatus_complete, parse_caldav_report_events, parse_calendar_home_set,
    parse_current_user_principal, parse_icloud_calendars_list, resolve_caldav_href,
    xml_propfind_calendar_home, xml_propfind_calendars, xml_propfind_principal,
    xml_report_events_range,
};
use day0_core::model::CalendarEvent;

use crate::ui::google_sync::http_request_with_redirects;

/// 苹果 iCloud CalDAV 运行时同步状态（未连接时零网络请求、零后台开销）。
#[derive(Default)]
pub struct ICloudSyncRuntime {
    pub connecting: bool,
    pub syncing: bool,
    pub last_synced_at: Option<Instant>,
    pub last_sync_summary: Option<String>,
    pub error: Option<String>,
    pub sync_gen: u64,
    pub account_gen: u64,
}

impl ICloudSyncRuntime {
    /// 自动轮询间隔：10 分钟，仅在已启用至少一个苹果日历且当前空闲时触发。
    pub fn needs_auto_sync(&self, cfg: &ICloudCalendarConfig) -> bool {
        if self.syncing || self.connecting || !cfg.has_enabled_calendars() {
            return false;
        }
        match self.last_synced_at {
            None => true,
            Some(at) => at.elapsed().as_secs() >= 10 * 60,
        }
    }
}

pub struct ICloudPullResult {
    pub calendar_results: Vec<(String, Vec<CalendarEvent>)>,
    pub window_range: (NaiveDate, NaiveDate),
    pub errors: Vec<String>,
}

fn basic_auth_header(apple_id: &str, app_password: &str) -> String {
    let raw = format!("{}:{}", apple_id.trim(), app_password.trim());
    format!("Basic {}", base64_encode(raw.as_bytes()))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 连接苹果 iCloud CalDAV 并自动发现当前账号下的所有 `VEVENT` 日历集合。
pub fn connect_and_discover_icloud(
    apple_id: &str,
    app_password: &str,
) -> Result<ICloudCalendarConfig, String> {
    let id = apple_id.trim();
    let pw = app_password.trim();
    if id.is_empty() || pw.is_empty() {
        return Err("请填写 Apple ID 与 App 专用密码".to_string());
    }
    let auth = basic_auth_header(id, pw);
    let xml_headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "0"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];

    // 1. 发现 current-user-principal（自动跟随 caldav.icloud.com -> pXX-caldav.icloud.com 重定向）
    let (st1, url1, body1) = http_request_with_redirects(
        "PROPFIND",
        "https://caldav.icloud.com/",
        &xml_headers,
        Some(xml_propfind_principal().as_bytes()),
    )?;
    if st1 == 401 || st1 == 403 {
        return Err("Apple ID 或 App 专用密码无效".to_string());
    }
    if !(200..300).contains(&st1) {
        return Err(format!("连接 iCloud 失败 (HTTP {st1})"));
    }
    let mut base_url = extract_origin(&url1);
    let principal_href = parse_current_user_principal(&body1)
        .ok_or_else(|| "未发现 iCloud 用户主体路径".to_string())?;

    // 2. 发现 calendar-home-set
    let principal_url = resolve_caldav_href(&base_url, &principal_href);
    let (st2, url2, body2) = http_request_with_redirects(
        "PROPFIND",
        &principal_url,
        &xml_headers,
        Some(xml_propfind_calendar_home().as_bytes()),
    )?;
    if !(200..300).contains(&st2) {
        return Err(format!("查询 iCloud 日历目录失败 (HTTP {st2})"));
    }
    base_url = extract_origin(&url2);
    let home_href = parse_calendar_home_set(&body2)
        .ok_or_else(|| "未发现 iCloud 日历主目录".to_string())?;

    // 3. 枚举全部日历集合（Depth: 1）
    let home_url = resolve_caldav_href(&base_url, &home_href);
    let list_headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "1"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];
    let (st3, url3, body3) = http_request_with_redirects(
        "PROPFIND",
        &home_url,
        &list_headers,
        Some(xml_propfind_calendars().as_bytes()),
    )?;
    if !(200..300).contains(&st3) {
        return Err(format!("读取 iCloud 日历列表失败 (HTTP {st3})"));
    }
    base_url = extract_origin(&url3);
    let calendars = parse_icloud_calendars_list(&body3);
    if calendars.is_empty() {
        return Err("当前 iCloud 账号下未找到可用日历".to_string());
    }
    let default_write_href = calendars[0].href.clone();

    Ok(ICloudCalendarConfig {
        enabled: true,
        apple_id: id.to_string(),
        app_password: pw.to_string(),
        base_url,
        principal_href,
        calendar_home_href: home_href,
        default_write_href,
        calendars,
    })
}

/// 拉取所有已启用的苹果 iCloud 日历事件（过去 90 天至未来 365 天）。
pub fn pull_icloud_calendars(cfg: &ICloudCalendarConfig, today: NaiveDate) -> ICloudPullResult {
    let window_range = (today - Duration::days(90), today + Duration::days(365));
    let mut out = ICloudPullResult {
        calendar_results: Vec::new(),
        window_range,
        errors: Vec::new(),
    };
    if !cfg.is_connected() {
        return out;
    }

    let auth = basic_auth_header(&cfg.apple_id, &cfg.app_password);
    let headers = [
        ("Authorization", auth.as_str()),
        ("Depth", "1"),
        ("Content-Type", "application/xml; charset=utf-8"),
    ];
    let report_body = xml_report_events_range(window_range.0, window_range.1);

    for cal in &cfg.calendars {
        if !cal.enabled || cal.href.trim().is_empty() {
            continue;
        }
        let cal_url = resolve_caldav_href(&cfg.base_url, &cal.href);
        let source_tag = icloud_source_tag(&cal.href);
        match http_request_with_redirects("REPORT", &cal_url, &headers, Some(report_body.as_bytes())) {
            Ok((status, _, body)) if (200..300).contains(&status) => {
                if !is_caldav_multistatus_complete(&body) {
                    out.errors.push(format!("{} (响应不完整)", cal.name));
                } else {
                    let events = parse_caldav_report_events(&body, &cal.href, cal.color);
                    out.calendar_results.push((source_tag, events));
                }
            }
            Ok((401, _, _)) | Ok((403, _, _)) => {
                out.errors.push("iCloud 认证已失效，请重新连接".to_string());
                break;
            }
            Ok((status, _, _)) => {
                out.errors.push(format!("{} (HTTP {status})", cal.name));
            }
            Err(e) => {
                out.errors.push(format!("{}: {e}", cal.name));
            }
        }
    }

    out
}

/// 双向推送：将新建或修改的日程以 RFC 4791 `.ics` `PUT` 到苹果 iCloud 日历，返回 `(external_source, resource_href)`。
pub fn push_icloud_upsert(
    cfg: &ICloudCalendarConfig,
    ev: &CalendarEvent,
) -> Result<(String, String), String> {
    if ev.external_id.as_deref().is_some_and(|id| id.contains('#')) {
        return Err("复合重复事件暂不支持直接修改云端".to_string());
    }
    let target_cal_href = ev
        .external_source
        .as_deref()
        .and_then(|s| s.strip_prefix("icloud:"))
        .filter(|h| !h.is_empty())
        .or_else(|| cfg.write_calendar_href())
        .ok_or_else(|| "未选择可写入的苹果日历".to_string())?;

    let (resource_href, ics_body) = build_icloud_put_payload(target_cal_href, ev);
    let url = resolve_caldav_href(&cfg.base_url, &resource_href);
    let auth = basic_auth_header(&cfg.apple_id, &cfg.app_password);
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "text/calendar; charset=utf-8"),
    ];
    let (status, _, _) =
        http_request_with_redirects("PUT", &url, &headers, Some(ics_body.as_bytes()))?;
    if (200..300).contains(&status) {
        Ok((icloud_source_tag(target_cal_href), resource_href))
    } else {
        Err(format!("写入 iCloud 日程失败 (HTTP {status})"))
    }
}

/// 双向推送：删除苹果 iCloud 日历上的对应 `.ics` 资源。
pub fn push_icloud_delete(cfg: &ICloudCalendarConfig, resource_href: &str) -> Result<(), String> {
    if resource_href.contains('#') {
        return Err("复合重复事件暂不支持直接删除云端".to_string());
    }
    let clean = resource_href.trim();
    if clean.is_empty() {
        return Ok(());
    }
    let url = resolve_caldav_href(&cfg.base_url, clean);
    let auth = basic_auth_header(&cfg.apple_id, &cfg.app_password);
    let (status, _, _) =
        http_request_with_redirects("DELETE", &url, &[("Authorization", auth.as_str())], None)?;
    if (200..300).contains(&status) || status == 404 || status == 410 {
        Ok(())
    } else {
        Err(format!("删除 iCloud 日程失败 (HTTP {status})"))
    }
}
