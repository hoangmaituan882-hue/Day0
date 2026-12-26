use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use chrono::{
    DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{
    CalendarColor, CalendarEvent, MAX_DAY_END_MINS, MonthlyRuleMode, PrepKind, Recurrence,
    RecurrenceEnd, RecurrenceRule,
};

/// 单条 iCal (`.ics`) 订阅源配置（支持 Google 日历秘密地址、iCloud、节假日订阅等）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcsFeedConfig {
    pub id: String,
    pub name: String,
    pub url: String,
    pub color: CalendarColor,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn default_primary_calendar() -> String {
    "primary".to_string()
}

/// 谷歌日历双向同步与 iCal 订阅持久化配置（独立保存于 SQLite `kv` 表 `google_cal_cfg` 键）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleCalendarConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub token_expires_at: i64,
    #[serde(default)]
    pub account_email: String,
    #[serde(default = "default_primary_calendar")]
    pub calendar_id: String,
    #[serde(default)]
    pub ics_feeds: Vec<IcsFeedConfig>,
}

impl Default for GoogleCalendarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            client_id: String::new(),
            client_secret: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            token_expires_at: 0,
            account_email: String::new(),
            calendar_id: default_primary_calendar(),
            ics_feeds: Vec::new(),
        }
    }
}

impl GoogleCalendarConfig {
    pub fn is_oauth_connected(&self) -> bool {
        self.enabled
            && !self.refresh_token.trim().is_empty()
            && !self.client_id.trim().is_empty()
            && !self.client_secret.trim().is_empty()
    }

    pub fn has_any_sync_source(&self) -> bool {
        self.is_oauth_connected() || self.ics_feeds.iter().any(|f| f.enabled && !f.url.trim().is_empty())
    }

    pub fn oauth_source_tag(&self) -> String {
        let cal = if self.calendar_id.trim().is_empty() {
            "primary"
        } else {
            self.calendar_id.trim()
        };
        format!("gcal:{cal}")
    }
}

pub fn ics_source_tag(feed_id: &str) -> String {
    format!("ics:{feed_id}")
}

/// 将 Google Calendar API v3 的 11 种 `colorId` 映射为 Day0 10 色语义色系。
pub fn gcal_color_to_day0(color_id: Option<&str>) -> CalendarColor {
    match color_id.unwrap_or("") {
        "1" => CalendarColor::Lavender, // Lavender
        "2" => CalendarColor::Mint,     // Sage
        "3" => CalendarColor::Lavender, // Grape
        "4" => CalendarColor::Rose,     // Flamingo
        "5" => CalendarColor::Sun,      // Banana
        "6" => CalendarColor::Amber,    // Tangerine
        "7" => CalendarColor::Sky,      // Peacock
        "8" => CalendarColor::Slate,    // Graphite
        "9" => CalendarColor::Sky,      // Blueberry
        "10" => CalendarColor::Teal,    // Basil
        "11" => CalendarColor::Coral,   // Tomato
        _ => CalendarColor::Sky,
    }
}

/// 将 Day0 语义色反向映射为最接近的 Google Calendar `colorId`。
pub fn day0_color_to_gcal_id(color: CalendarColor) -> &'static str {
    match color {
        CalendarColor::Coral => "11",
        CalendarColor::Amber => "6",
        CalendarColor::Sun => "5",
        CalendarColor::Mint => "2",
        CalendarColor::Teal => "10",
        CalendarColor::Sky => "7",
        CalendarColor::Lavender => "1",
        CalendarColor::Rose => "4",
        CalendarColor::Mocha => "8",
        CalendarColor::Slate => "8",
    }
}

/// 稳定的外部事件本地 ID 生成器（确保重复拉取幂等更新而不产生重复副本）。
pub fn stable_external_event_id(source_tag: &str, external_id: &str) -> String {
    let mut h = DefaultHasher::new();
    source_tag.hash(&mut h);
    external_id.hash(&mut h);
    format!("ext-{:016x}", h.finish())
}

// ───────────────────────── Google Calendar API v3 解析与序列化 ─────────────────────────

#[derive(Clone, Debug, Default)]
pub struct ParsedGcalSyncBatch {
    pub upserts: Vec<CalendarEvent>,
    pub cancelled_external_ids: Vec<String>,
    pub next_page_token: Option<String>,
}

pub fn parse_gcal_primary_email(raw: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("解析日历信息失败: {e}"))?;
    let email = v
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| v.get("summary").and_then(Value::as_str))
        .unwrap_or("primary")
        .to_string();
    Ok(email)
}

pub fn parse_gcal_event_id(raw: &str) -> Option<String> {
    let v: Value = serde_json::from_str(raw).ok()?;
    v.get("id").and_then(Value::as_str).map(ToString::to_string)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthTokenReply {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in_secs: i64,
}

pub fn parse_oauth_token_response(raw: &str) -> Result<OAuthTokenReply, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("解析 OAuth 响应失败：{e}"))?;
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        let desc = v
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or(err);
        return Err(format!("Google 授权失败：{desc}"));
    }
    let access_token = v
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if access_token.is_empty() {
        return Err("Google 授权响应缺少 access_token".to_string());
    }
    let refresh_token = v
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let expires_in_secs = v.get("expires_in").and_then(Value::as_i64).unwrap_or(3500);
    Ok(OAuthTokenReply {
        access_token,
        refresh_token,
        expires_in_secs,
    })
}

fn ics_code_to_weekday_idx(code: &str) -> Option<u8> {
    match code {
        "MO" => Some(0),
        "TU" => Some(1),
        "WE" => Some(2),
        "TH" => Some(3),
        "FR" => Some(4),
        "SA" => Some(5),
        "SU" => Some(6),
        _ => None,
    }
}

fn weekday_idx_to_ics_code(idx: u8) -> &'static str {
    match idx {
        0 => "MO",
        1 => "TU",
        2 => "WE",
        3 => "TH",
        4 => "FR",
        5 => "SA",
        _ => "SU",
    }
}

fn parse_rrule_until(val: &str) -> Option<NaiveDate> {
    let v = val.trim();
    if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(v, "%Y%m%d").ok();
    }
    if v.ends_with('Z') && v.len() >= 16 {
        let ndt = NaiveDateTime::parse_from_str(v.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
        if v.get(9..15) == Some("235959") {
            return Some(ndt.date());
        }
        let utc = chrono::Utc.from_utc_datetime(&ndt);
        return Some(utc.with_timezone(&Local).date_naive());
    }
    if v.len() >= 15 {
        let ndt = NaiveDateTime::parse_from_str(v.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
        return Some(ndt.date());
    }
    None
}

fn parse_ordinal_byday(token: &str) -> Option<(i8, u8)> {
    if token.len() < 3 || !token.is_ascii() {
        return None;
    }
    let split = token.len() - 2;
    let wd = ics_code_to_weekday_idx(&token[split..])?;
    let ord: i8 = token[..split].parse().ok()?;
    if matches!(ord, 1..=4 | -1) {
        Some((ord, wd))
    } else {
        None
    }
}

/// 解析 RFC 5545 `RRULE`（支持 DAILY/WEEKLY/MONTHLY/YEARLY、INTERVAL=1..99、
/// 多选星期 `BYDAY=TU,TH`、月度序数 `BYDAY=2TU`/`-1FR`、`UNTIL` 与 `COUNT`）。
pub fn parse_rrule_full(rrule: &str, start_date: NaiveDate) -> (Recurrence, Option<RecurrenceRule>) {
    let trimmed = rrule.trim();
    let body = trimmed
        .strip_prefix("RRULE:")
        .or_else(|| trimmed.strip_prefix("rrule:"))
        .unwrap_or(trimmed);

    let mut freq: Option<&str> = None;
    let mut interval: u16 = 1;
    let mut end = RecurrenceEnd::Never;
    let mut byday: Option<String> = None;
    let mut bymonthday: Option<String> = None;
    let mut bymonth: Option<String> = None;

    for part in body.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((raw_k, raw_v)) = part.split_once('=') else {
            continue;
        };
        let key = raw_k.trim().to_ascii_uppercase();
        let val = raw_v.trim().to_ascii_uppercase();
        match key.as_str() {
            "FREQ" => {
                freq = Some(match val.as_str() {
                    "DAILY" => "DAILY",
                    "WEEKLY" => "WEEKLY",
                    "MONTHLY" => "MONTHLY",
                    "YEARLY" => "YEARLY",
                    _ => return (Recurrence::None, None),
                });
            }
            "INTERVAL" => match val.parse::<u16>() {
                Ok(n) if (1..=99).contains(&n) => interval = n,
                _ => return (Recurrence::None, None),
            },
            "COUNT" => match val.parse::<u32>() {
                Ok(c) if c > 0 => end = RecurrenceEnd::Count(c),
                _ => return (Recurrence::None, None),
            },
            "UNTIL" => match parse_rrule_until(&val) {
                Some(d) => end = RecurrenceEnd::Until(d),
                None => return (Recurrence::None, None),
            },
            "BYMONTHDAY" => bymonthday = Some(val),
            "BYMONTH" => bymonth = Some(val),
            "BYDAY" => byday = Some(val),
            "BYYEARDAY" | "BYWEEKNO" | "BYSETPOS" | "BYHOUR" | "BYMINUTE" | "BYSECOND" => {
                return (Recurrence::None, None);
            }
            "WKST" => {}
            _ => {}
        }
    }

    let mut rule = RecurrenceRule {
        interval,
        by_weekdays: 0,
        monthly_mode: MonthlyRuleMode::DayOfMonth,
        end,
        exdates: Vec::new(),
    };

    let rec = match freq {
        Some("DAILY") => {
            if byday.is_some() || bymonthday.is_some() || bymonth.is_some() {
                return (Recurrence::None, None);
            }
            Recurrence::Daily
        }
        Some("WEEKLY") => {
            if bymonthday.is_some() || bymonth.is_some() {
                return (Recurrence::None, None);
            }
            match byday.as_deref() {
                None => Recurrence::Weekly,
                Some(days) => {
                    let mut mask = 0u8;
                    for tok in days.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        let Some(wd) = ics_code_to_weekday_idx(tok) else {
                            return (Recurrence::None, None);
                        };
                        mask |= 1u8 << wd;
                    }
                    if mask == 0 {
                        return (Recurrence::None, None);
                    }
                    let orig_bit = 1u8 << start_date.weekday().num_days_from_monday();
                    if mask == 0b001_1111 {
                        Recurrence::Weekdays
                    } else if mask == orig_bit {
                        Recurrence::Weekly
                    } else {
                        rule.by_weekdays = mask;
                        Recurrence::Weekly
                    }
                }
            }
        }
        Some("MONTHLY") => {
            if bymonth.is_some() {
                return (Recurrence::None, None);
            }
            if let Some(days) = byday.as_deref() {
                if bymonthday.is_some() {
                    return (Recurrence::None, None);
                }
                let parts: Vec<&str> = days
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if parts.len() != 1 {
                    return (Recurrence::None, None);
                }
                let Some((nth, weekday)) = parse_ordinal_byday(parts[0]) else {
                    return (Recurrence::None, None);
                };
                rule.monthly_mode = MonthlyRuleMode::NthWeekday { nth, weekday };
                Recurrence::Monthly
            } else {
                match bymonthday.as_deref() {
                    None => Recurrence::Monthly,
                    Some(raw_md) => {
                        if raw_md.parse::<u32>().ok() == Some(start_date.day()) {
                            Recurrence::Monthly
                        } else {
                            return (Recurrence::None, None);
                        }
                    }
                }
            }
        }
        Some("YEARLY") => {
            if byday.is_some() {
                return (Recurrence::None, None);
            }
            if let Some(raw_m) = bymonth.as_deref()
                && raw_m.parse::<u32>().ok() != Some(start_date.month())
            {
                return (Recurrence::None, None);
            }
            if let Some(raw_md) = bymonthday.as_deref()
                && raw_md.parse::<u32>().ok() != Some(start_date.day())
            {
                return (Recurrence::None, None);
            }
            Recurrence::Yearly
        }
        _ => return (Recurrence::None, None),
    };

    (rec, rule.normalized())
}

/// 将 Day0 重复规则编码为标准 RFC 5545 `RRULE:...` 字符串。
pub fn recurrence_to_rrule(rec: Recurrence, rule: Option<&RecurrenceRule>) -> Option<String> {
    if !rec.is_recurring() {
        return None;
    }
    let interval = rule.map_or(1, |r| r.interval.clamp(1, 99));
    let by_weekdays = rule.map_or(0, |r| r.by_weekdays & 0x7F);
    let monthly_mode = rule.map_or(MonthlyRuleMode::DayOfMonth, |r| r.monthly_mode);
    let end = rule.map_or(RecurrenceEnd::Never, |r| r.end);

    let mut parts: Vec<String> = Vec::with_capacity(4);
    match rec {
        Recurrence::None => return None,
        Recurrence::Daily => parts.push("FREQ=DAILY".to_string()),
        Recurrence::Weekdays => {
            parts.push("FREQ=WEEKLY".to_string());
            if interval > 1 {
                parts.push(format!("INTERVAL={interval}"));
            }
            parts.push("BYDAY=MO,TU,WE,TH,FR".to_string());
        }
        Recurrence::Weekly => {
            parts.push("FREQ=WEEKLY".to_string());
            if interval > 1 {
                parts.push(format!("INTERVAL={interval}"));
            }
            if by_weekdays != 0 {
                let days = (0..7u8)
                    .filter(|&i| (by_weekdays & (1u8 << i)) != 0)
                    .map(weekday_idx_to_ics_code)
                    .collect::<Vec<_>>()
                    .join(",");
                parts.push(format!("BYDAY={days}"));
            }
        }
        Recurrence::Monthly => {
            parts.push("FREQ=MONTHLY".to_string());
            if interval > 1 {
                parts.push(format!("INTERVAL={interval}"));
            }
            if let MonthlyRuleMode::NthWeekday { nth, weekday } = monthly_mode {
                let clean_nth = match nth {
                    1..=4 => nth,
                    n if n < 0 => -1,
                    _ => 4,
                };
                parts.push(format!(
                    "BYDAY={}{}",
                    clean_nth,
                    weekday_idx_to_ics_code(weekday.min(6))
                ));
            }
        }
        Recurrence::Yearly => {
            parts.push("FREQ=YEARLY".to_string());
            if interval > 1 {
                parts.push(format!("INTERVAL={interval}"));
            }
        }
    }

    if rec == Recurrence::Daily && interval > 1 {
        parts.push(format!("INTERVAL={interval}"));
    }

    match end {
        RecurrenceEnd::Never => {}
        RecurrenceEnd::Until(d) => parts.push(format!("UNTIL={}", d.format("%Y%m%d"))),
        RecurrenceEnd::Count(n) if n > 0 => parts.push(format!("COUNT={n}")),
        RecurrenceEnd::Count(_) => {}
    }

    Some(format!("RRULE:{}", parts.join(";")))
}

fn parse_exdate_values(params: &str, val: &str) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    for part in val.split(',') {
        let tok = part.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((d, _, _)) = parse_ics_datetime(params, tok) {
            out.push(d);
        }
    }
    out
}

fn format_exdate_ics_line(exdates: &[NaiveDate]) -> Option<String> {
    if exdates.is_empty() {
        return None;
    }
    let mut sorted = exdates.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let list = sorted
        .iter()
        .map(|d| d.format("%Y%m%d").to_string())
        .collect::<Vec<_>>()
        .join(",");
    Some(format!("EXDATE;VALUE=DATE:{list}"))
}

fn parse_gcal_rfc3339_to_local(s: &str) -> Option<(NaiveDate, u16)> {
    let dt = DateTime::parse_from_rfc3339(s).ok()?;
    let local = dt.with_timezone(&Local);
    let date = local.date_naive();
    let mins = (local.hour() * 60 + local.minute()) as u16;
    Some((date, mins))
}

fn compose_notes_with_location(desc: &str, location: &str) -> String {
    let d = desc.trim();
    let l = location.trim();
    match (l.is_empty(), d.is_empty()) {
        (true, true) => String::new(),
        (true, false) => d.to_string(),
        (false, true) => format!("地点：{l}"),
        (false, false) => {
            if d.contains(l) {
                d.to_string()
            } else {
                format!("地点：{l}\n{d}")
            }
        }
    }
}

/// 解析 Google Calendar API v3 `events.list` 响应。
pub fn parse_gcal_events_list(
    raw: &str,
    source_tag: &str,
) -> Result<ParsedGcalSyncBatch, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("解析 Google 日历失败：{e}"))?;
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("API 错误");
        return Err(format!("Google Calendar API 错误：{msg}"));
    }
    let mut batch = ParsedGcalSyncBatch {
        next_page_token: v
            .get("nextPageToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string),
        ..Default::default()
    };
    let Some(items) = v.get("items").and_then(Value::as_array) else {
        return Ok(batch);
    };

    for item in items {
        let Some(ext_id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let status = item.get("status").and_then(Value::as_str).unwrap_or("confirmed");
        if status == "cancelled" {
            batch.cancelled_external_ids.push(ext_id.to_string());
            continue;
        }
        let Some(ev) = parse_single_gcal_item(item, ext_id, source_tag) else {
            continue;
        };
        batch.upserts.push(ev);
    }
    Ok(batch)
}

pub fn parse_single_gcal_item(
    item: &Value,
    ext_id: &str,
    source_tag: &str,
) -> Option<CalendarEvent> {
    let start_obj = item.get("start")?;
    let end_obj = item.get("end");

    let (start_date, end_date, all_day, start_min, end_min) =
        if let Some(sd_str) = start_obj.get("date").and_then(Value::as_str) {
            let sd = NaiveDate::parse_from_str(sd_str, "%Y-%m-%d").ok()?;
            let ed_excl = end_obj
                .and_then(|e| e.get("date"))
                .and_then(Value::as_str)
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                .unwrap_or(sd + Duration::days(1));
            let ed = (ed_excl - Duration::days(1)).max(sd);
            (sd, ed, true, 0u16, 0u16)
        } else {
            let sdt_str = start_obj.get("dateTime").and_then(Value::as_str)?;
            let (sd, sm) = parse_gcal_rfc3339_to_local(sdt_str)?;
            let (ed_raw, em_raw) = end_obj
                .and_then(|e| e.get("dateTime"))
                .and_then(Value::as_str)
                .and_then(parse_gcal_rfc3339_to_local)
                .unwrap_or((sd, (sm + 60).min(24 * 60)));
            let (ed, em) = normalize_timed_end(sd, sm, ed_raw, em_raw);
            (sd, ed, false, sm, em)
        };

    let title = item
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名")
        .to_string();
    let desc = item.get("description").and_then(Value::as_str).unwrap_or("");
    let loc = item.get("location").and_then(Value::as_str).unwrap_or("");
    let notes = compose_notes_with_location(desc, loc);
    let color = gcal_color_to_day0(item.get("colorId").and_then(Value::as_str));

    let (recurrence, mut recurrence_rule) = item
        .get("recurrence")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .find(|s| s.to_uppercase().starts_with("RRULE:"))
        })
        .map(|s| parse_rrule_full(s, start_date))
        .unwrap_or((Recurrence::None, None));

    if recurrence.is_recurring()
        && let Some(arr) = item.get("recurrence").and_then(Value::as_array)
    {
        let mut exdates = Vec::new();
        for entry in arr.iter().filter_map(Value::as_str) {
            if let Some((lhs, val)) = entry.split_once(':') {
                let (prop, params) = lhs.split_once(';').unwrap_or((lhs, ""));
                if prop.trim().eq_ignore_ascii_case("EXDATE") {
                    exdates.extend(parse_exdate_values(params, val));
                }
            }
        }
        if !exdates.is_empty() {
            let mut rule = recurrence_rule.unwrap_or_default();
            rule.exdates.extend(exdates);
            recurrence_rule = rule.normalized();
        }
    }

    let recurrence_parent_id = item
        .get("recurringEventId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|pid| stable_external_event_id(source_tag, pid));
    let original_start_date = item.get("originalStartTime").and_then(|ost| {
        ost.get("date")
            .and_then(Value::as_str)
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .or_else(|| {
                ost.get("dateTime")
                    .and_then(Value::as_str)
                    .and_then(parse_gcal_rfc3339_to_local)
                    .map(|(d, _)| d)
            })
    });

    let status = item.get("status").and_then(Value::as_str).unwrap_or("confirmed");
    let striped = status.eq_ignore_ascii_case("tentative");

    Some(CalendarEvent {
        id: stable_external_event_id(source_tag, ext_id),
        title,
        notes,
        start_date,
        end_date,
        all_day,
        start_min,
        end_min,
        color,
        recurrence,
        todo_id: None,
        completed: false,
        secondary: false,
        icon: None,
        solid_accent: false,
        prep_mins: 0,
        prep_kind: PrepKind::None,
        striped,
        external_source: Some(source_tag.to_string()),
        external_id: Some(ext_id.to_string()),
        recurrence_rule,
        recurrence_parent_id,
        original_start_date,
    })
}

fn normalize_timed_end(
    start_date: NaiveDate,
    start_min: u16,
    end_date: NaiveDate,
    end_min: u16,
) -> (NaiveDate, u16) {
    if end_date == start_date {
        let em = if end_min <= start_min {
            (start_min + 30).min(24 * 60)
        } else {
            end_min.min(24 * 60)
        };
        (start_date, em)
    } else if end_date == start_date + Duration::days(1) && end_min <= 4 * 60 {
        // 跨午夜短深夜事件保留在同一天 `1441..=1680`（配合深夜同日显示）
        let em = (24 * 60 + end_min).min(MAX_DAY_END_MINS);
        (start_date, em)
    } else if end_date > start_date {
        // 跨夜（超过次日 04:00）或多日定时事件保留真实结束日期与结束时刻，避免静默截断为 1 小时
        (end_date, end_min.min(24 * 60))
    } else {
        (start_date, (start_min + 60).min(24 * 60))
    }
}

fn timed_event_end_date_mins(ev: &CalendarEvent) -> (NaiveDate, u16) {
    if ev.end_date > ev.start_date {
        let extra_days = i64::from(ev.end_min / (24 * 60));
        (
            ev.end_date + Duration::days(extra_days),
            ev.end_min % (24 * 60),
        )
    } else {
        let eff_end = ev.effective_end_min();
        if eff_end >= 24 * 60 {
            (
                ev.start_date + Duration::days(1),
                (eff_end - 24 * 60).min(23 * 60 + 59),
            )
        } else {
            (ev.start_date, eff_end)
        }
    }
}

/// 将 Day0 本地日程序列化为 Google Calendar API v3 创建/更新请求 JSON。
pub fn event_to_gcal_payload(ev: &CalendarEvent) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("summary".into(), json!(ev.title));
    if !ev.notes.trim().is_empty() {
        obj.insert("description".into(), json!(ev.notes));
    }
    obj.insert("colorId".into(), json!(day0_color_to_gcal_id(ev.color)));
    if ev.striped {
        obj.insert("status".into(), json!("tentative"));
    }

    if ev.all_day {
        let end_excl = ev.end_date.max(ev.start_date) + Duration::days(1);
        obj.insert(
            "start".into(),
            json!({ "date": ev.start_date.format("%Y-%m-%d").to_string() }),
        );
        obj.insert(
            "end".into(),
            json!({ "date": end_excl.format("%Y-%m-%d").to_string() }),
        );
    } else {
        let (start_dt, start_offset_secs) =
            naive_date_mins_to_local_rfc3339_and_offset(ev.start_date, ev.start_min);
        let (ed, em) = timed_event_end_date_mins(ev);
        let end_dt = naive_date_mins_to_local_rfc3339(ed, em);
        if ev.recurrence.is_recurring() {
            let tz = local_iana_or_offset_tz(start_offset_secs);
            obj.insert("start".into(), json!({ "dateTime": start_dt, "timeZone": tz }));
            obj.insert("end".into(), json!({ "dateTime": end_dt, "timeZone": tz }));
        } else {
            obj.insert("start".into(), json!({ "dateTime": start_dt }));
            obj.insert("end".into(), json!({ "dateTime": end_dt }));
        }
    }

    if let Some(rrule) = recurrence_to_rrule(ev.recurrence, ev.recurrence_rule.as_ref()) {
        let mut lines = vec![rrule];
        if let Some(ex_line) = ev
            .recurrence_rule
            .as_ref()
            .and_then(|r| format_exdate_ics_line(&r.exdates))
        {
            lines.push(ex_line);
        }
        obj.insert("recurrence".into(), json!(lines));
    }
    Value::Object(obj)
}

fn resolve_local_datetime(date: NaiveDate, mins: u16) -> Option<DateTime<Local>> {
    let clamped = mins.min(23 * 60 + 59);
    let t = NaiveTime::from_hms_opt((clamped / 60) as u32, (clamped % 60) as u32, 0)?;
    let ndt = NaiveDateTime::new(date, t);
    Local
        .from_local_datetime(&ndt)
        .earliest()
        .or_else(|| Local.from_local_datetime(&(ndt + Duration::hours(1))).earliest())
        .or_else(|| Local.from_local_datetime(&(ndt + Duration::hours(2))).earliest())
}

fn local_iana_or_offset_tz(offset_secs: i32) -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let t = tz.trim();
        if !t.is_empty() && (t.contains('/') || t.eq_ignore_ascii_case("UTC")) {
            return t.to_string();
        }
    }
    if offset_secs == 0 {
        return "UTC".to_string();
    }
    if offset_secs % 3600 == 0 {
        let hours = offset_secs / 3600;
        if (-12..=14).contains(&hours) {
            // IANA Etc/GMT 符号与 UTC 偏移相反（UTC+8 对应 Etc/GMT-8）
            return format!("Etc/GMT{:+}", -hours);
        }
    }
    match offset_secs {
        19_800 => "Asia/Kolkata".to_string(),
        20_700 => "Asia/Kathmandu".to_string(),
        23_400 => "Asia/Yangon".to_string(),
        12_600 => "Asia/Tehran".to_string(),
        16_200 => "Asia/Kabul".to_string(),
        34_200 => "Australia/Adelaide".to_string(),
        -12_600 => "America/St_Johns".to_string(),
        31_500 => "Australia/Eucla".to_string(),
        45_900 => "Pacific/Chatham".to_string(),
        _ => {
            let hours = (offset_secs as f64 / 3600.0).round() as i32;
            let clamped = hours.clamp(-12, 14);
            if clamped == 0 {
                "UTC".to_string()
            } else {
                format!("Etc/GMT{:+}", -clamped)
            }
        }
    }
}

fn naive_date_mins_to_local_rfc3339_and_offset(date: NaiveDate, mins: u16) -> (String, i32) {
    match resolve_local_datetime(date, mins) {
        Some(ldt) => (ldt.to_rfc3339(), ldt.offset().local_minus_utc()),
        None => {
            let clamped = mins.min(23 * 60 + 59);
            (
                format!(
                    "{}T{:02}:{:02}:00Z",
                    date.format("%Y-%m-%d"),
                    clamped / 60,
                    clamped % 60
                ),
                0,
            )
        }
    }
}

fn naive_date_mins_to_local_rfc3339(date: NaiveDate, mins: u16) -> String {
    naive_date_mins_to_local_rfc3339_and_offset(date, mins).0
}

// ───────────────────────── RFC 5545 iCalendar (.ics) 解析与导出 ─────────────────────────

fn unfold_ics_lines(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(prev) = lines.last_mut() {
                prev.push_str(rest);
            }
        } else {
            lines.push(line.to_string());
        }
    }
    lines
}

fn unescape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// 解析 iCalendar `DTSTART` / `DTEND` 值：返回 `(date, minutes_opt, is_all_day)`。
fn parse_ics_datetime(params: &str, val: &str) -> Option<(NaiveDate, Option<u16>, bool)> {
    let v = val.trim();
    let is_date_param = params.to_uppercase().contains("VALUE=DATE")
        && !params.to_uppercase().contains("VALUE=DATE-TIME");

    if is_date_param || (v.len() == 8 && v.chars().all(|c| c.is_ascii_digit())) {
        let d = NaiveDate::parse_from_str(v.get(0..8)?, "%Y%m%d").ok()?;
        return Some((d, None, true));
    }

    // UTC 时间：`20261224T070000Z`
    if v.ends_with('Z') && v.len() >= 16 {
        let ndt = NaiveDateTime::parse_from_str(v.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
        let utc = chrono::Utc.from_utc_datetime(&ndt);
        let local = utc.with_timezone(&Local);
        let mins = (local.hour() * 60 + local.minute()) as u16;
        return Some((local.date_naive(), Some(mins), false));
    }

    // 本地或带 TZID 时间：`20261224T150000`
    if v.len() >= 15 {
        let ndt = NaiveDateTime::parse_from_str(v.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
        let mins = (ndt.hour() * 60 + ndt.minute()) as u16;
        return Some((ndt.date(), Some(mins), false));
    }

    None
}

/// 检查 iCalendar (`.ics`) 文本是否包含完整的 `END:VCALENDAR` 结束标记（防止网络截断误删订阅日程）。
pub fn is_ics_complete(raw: &str) -> bool {
    raw.lines().any(|line| {
        line.trim_end_matches('\r')
            .trim()
            .eq_ignore_ascii_case("END:VCALENDAR")
    })
}

/// 解析 RFC 5545 `DURATION` 属性值（如 `PT1H30M`、`PT45M`、`PT2H`、`P1D`、`P1W`）。
fn parse_ics_duration(raw: &str) -> Option<Duration> {
    let s = raw.trim().to_ascii_uppercase();
    let s = s.strip_prefix('+').unwrap_or(&s);
    if s.starts_with('-') {
        return None;
    }
    let rest = s.strip_prefix('P')?;
    let mut weeks: i64 = 0;
    let mut days: i64 = 0;
    let mut hours: i64 = 0;
    let mut mins: i64 = 0;
    let mut secs: i64 = 0;
    let mut in_time = false;
    let mut num = 0i64;
    let mut has_digit = false;

    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            num = num.checked_mul(10)?.checked_add((ch as u8 - b'0') as i64)?;
            has_digit = true;
            continue;
        }
        if ch == 'T' {
            if has_digit {
                return None;
            }
            in_time = true;
            continue;
        }
        if !has_digit {
            return None;
        }
        match (in_time, ch) {
            (false, 'W') => weeks = weeks.checked_add(num)?,
            (false, 'D') => days = days.checked_add(num)?,
            (true, 'H') => hours = hours.checked_add(num)?,
            (true, 'M') => mins = mins.checked_add(num)?,
            (true, 'S') => secs = secs.checked_add(num)?,
            _ => return None,
        }
        num = 0;
        has_digit = false;
    }
    if has_digit {
        return None;
    }
    let total_secs = weeks
        .checked_mul(7 * 86_400)?
        .checked_add(days.checked_mul(86_400)?)?
        .checked_add(hours.checked_mul(3_600)?)?
        .checked_add(mins.checked_mul(60)?)?
        .checked_add(secs)?;
    if total_secs <= 0 {
        None
    } else {
        Some(Duration::seconds(total_secs))
    }
}

/// 解析 RFC 5545 `.ics` 文本为 Day0 日程列表（兼容 Google 秘密 iCal 地址、iCloud 与标准 `.ics` 订阅）。
pub fn parse_ics_events(
    raw: &str,
    feed_id: &str,
    default_color: CalendarColor,
) -> Vec<CalendarEvent> {
    let source_tag = ics_source_tag(feed_id);
    parse_ics_events_with_source(raw, &source_tag, default_color)
}

/// 按自定义 `source_tag`（如 `ics:<id>` 或 `icloud:<href>`）解析 RFC 5545 `.ics` 文本，
/// 自动跳过 `VEVENT` 内部嵌套的 `VALARM` 提醒子块以免污染标题与备注。
pub fn parse_ics_events_with_source(
    raw: &str,
    source_tag: &str,
    default_color: CalendarColor,
) -> Vec<CalendarEvent> {
    let source_tag = source_tag.to_string();
    let lines = unfold_ics_lines(raw);
    let mut out: Vec<CalendarEvent> = Vec::new();
    let mut in_vevent = false;
    let mut in_valarm = false;

    let mut uid = String::new();
    let mut summary = String::new();
    let mut desc = String::new();
    let mut location = String::new();
    let mut dtstart: Option<(NaiveDate, Option<u16>, bool)> = None;
    let mut dtend: Option<(NaiveDate, Option<u16>, bool)> = None;
    let mut duration: Option<Duration> = None;
    let mut raw_rrule: Option<String> = None;
    let mut exdates: Vec<NaiveDate> = Vec::new();
    let mut recurrence_id: Option<NaiveDate> = None;
    let mut status = String::new();
    let mut seq_idx = 0usize;

    for line in lines {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_vevent = true;
            in_valarm = false;
            uid.clear();
            summary.clear();
            desc.clear();
            location.clear();
            dtstart = None;
            dtend = None;
            duration = None;
            raw_rrule = None;
            exdates.clear();
            recurrence_id = None;
            status.clear();
            continue;
        }
        if line.eq_ignore_ascii_case("BEGIN:VALARM") {
            if in_vevent {
                in_valarm = true;
            }
            continue;
        }
        if line.eq_ignore_ascii_case("END:VALARM") {
            in_valarm = false;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VEVENT") {
            in_valarm = false;
            if in_vevent {
                in_vevent = false;
                if status.eq_ignore_ascii_case("CANCELLED") {
                    continue;
                }
                let Some((sd, sm_opt, all_day)) = dtstart else {
                    continue;
                };
                seq_idx += 1;
                let ext_id = if uid.trim().is_empty() {
                    format!("anon-{seq_idx}-{sd}")
                } else {
                    uid.trim().to_string()
                };
                let (end_date, start_min, end_min) = if all_day {
                    let ed_excl = dtend
                        .map(|(d, _, _)| d)
                        .or_else(|| {
                            duration.map(|dur| sd + Duration::days(dur.num_days().max(1)))
                        })
                        .unwrap_or(sd + Duration::days(1));
                    let ed = (ed_excl - Duration::days(1)).max(sd);
                    (ed, 0u16, 0u16)
                } else {
                    let sm = sm_opt.unwrap_or(9 * 60);
                    let (ed_raw, em_raw) = if let Some((d, m, _)) = dtend {
                        (d, m.unwrap_or((sm + 60).min(24 * 60)))
                    } else if let Some(dur) = duration {
                        let start_ndt = NaiveDateTime::new(
                            sd,
                            NaiveTime::from_hms_opt((sm / 60) as u32, (sm % 60) as u32, 0)
                                .unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
                        );
                        let end_ndt = start_ndt + dur;
                        (
                            end_ndt.date(),
                            (end_ndt.hour() * 60 + end_ndt.minute()) as u16,
                        )
                    } else {
                        (sd, (sm + 60).min(24 * 60))
                    };
                    let (ed, em) = normalize_timed_end(sd, sm, ed_raw, em_raw);
                    (ed, sm, em)
                };
                let title = if summary.trim().is_empty() {
                    "未命名".to_string()
                } else {
                    summary.trim().to_string()
                };
                let notes = compose_notes_with_location(&desc, &location);
                let striped = status.eq_ignore_ascii_case("TENTATIVE");
                let (recurrence, mut recurrence_rule) = raw_rrule
                    .as_deref()
                    .map(|r| parse_rrule_full(r, sd))
                    .unwrap_or((Recurrence::None, None));
                if recurrence.is_recurring() && !exdates.is_empty() {
                    let mut rule = recurrence_rule.unwrap_or_default();
                    rule.exdates.extend(exdates.iter().copied());
                    recurrence_rule = rule.normalized();
                }
                let (event_id, recurrence_parent_id, original_start_date) =
                    if let Some(orig_d) = recurrence_id {
                        let parent_id = stable_external_event_id(&source_tag, &ext_id);
                        let unique_key = format!("{ext_id}#{}", orig_d.format("%Y%m%d"));
                        (
                            stable_external_event_id(&source_tag, &unique_key),
                            Some(parent_id),
                            Some(orig_d),
                        )
                    } else {
                        (stable_external_event_id(&source_tag, &ext_id), None, None)
                    };
                out.push(CalendarEvent {
                    id: event_id,
                    title,
                    notes,
                    start_date: sd,
                    end_date,
                    all_day,
                    start_min,
                    end_min,
                    color: default_color,
                    recurrence,
                    todo_id: None,
                    completed: false,
                    secondary: false,
                    icon: None,
                    solid_accent: false,
                    prep_mins: 0,
                    prep_kind: PrepKind::None,
                    striped,
                    external_source: Some(source_tag.clone()),
                    external_id: Some(ext_id),
                    recurrence_rule,
                    recurrence_parent_id,
                    original_start_date,
                });
            }
            continue;
        }
        if !in_vevent || in_valarm {
            continue;
        }
        let Some((lhs, val)) = line.split_once(':') else {
            continue;
        };
        let (prop_name, params) = lhs.split_once(';').unwrap_or((lhs, ""));
        match prop_name.to_uppercase().as_str() {
            "UID" => uid = val.trim().to_string(),
            "SUMMARY" => summary = unescape_ics_text(val),
            "DESCRIPTION" => desc = unescape_ics_text(val),
            "LOCATION" => location = unescape_ics_text(val),
            "DTSTART" => dtstart = parse_ics_datetime(params, val),
            "DTEND" => dtend = parse_ics_datetime(params, val),
            "DURATION" => duration = parse_ics_duration(val),
            "RRULE" => raw_rrule = Some(val.trim().to_string()),
            "EXDATE" => exdates.extend(parse_exdate_values(params, val)),
            "RECURRENCE-ID" => {
                if let Some((d, _, _)) = parse_ics_datetime(params, val) {
                    recurrence_id = Some(d);
                }
            }
            "STATUS" => status = val.trim().to_string(),
            _ => {}
        }
    }

    // RFC 5545 §3.8.4.4: a RECURRENCE-ID override implicitly suppresses that occurrence
    // on the matching recurring master even when no redundant EXDATE is present.
    let mut implicit_exdates: HashMap<String, Vec<NaiveDate>> = HashMap::new();
    for ev in &out {
        if let (Some(pid), Some(orig_d)) = (
            ev.recurrence_parent_id.as_deref(),
            ev.original_start_date,
        ) {
            implicit_exdates
                .entry(pid.to_string())
                .or_default()
                .push(orig_d);
        }
    }
    if !implicit_exdates.is_empty() {
        for ev in &mut out {
            if ev.recurrence.is_recurring()
                && let Some(dates) = implicit_exdates.get(&ev.id)
            {
                let mut rule = ev.recurrence_rule.take().unwrap_or_default();
                rule.exdates.extend(dates.iter().copied());
                ev.recurrence_rule = rule.normalized();
            }
        }
    }

    out
}

fn normalize_ics_uid(raw_id: &str, fallback_id: &str) -> String {
    let candidate = raw_id.trim();
    let candidate = if candidate.is_empty() {
        fallback_id.trim()
    } else {
        candidate
    };
    let normalized = if candidate.contains('/') {
        let (path_part, frag) = candidate
            .split_once('#')
            .map_or((candidate, None), |(p, f)| (p, Some(f.trim())));
        let tail = path_part.rsplit('/').next().unwrap_or("");
        let stem = tail.strip_suffix(".ics").unwrap_or(tail).trim();
        let base = if stem.is_empty() {
            fallback_id.trim()
        } else {
            stem
        };
        match frag {
            Some(f) if !f.is_empty() => format!("{base}-{f}"),
            _ => base.to_string(),
        }
    } else {
        candidate.to_string()
    };
    if normalized.contains('@') {
        normalized
    } else {
        format!("{normalized}@day0.local")
    }
}

/// 将 Day0 日程导出为标准 RFC 5545 `.ics` 文本（可直接导入 Google 日历 / Apple 日历 / Outlook）。
pub fn export_events_to_ics(events: &[CalendarEvent]) -> String {
    let mut out = String::with_capacity(events.len() * 240 + 256);
    out.push_str("BEGIN:VCALENDAR\r\n");
    out.push_str("VERSION:2.0\r\n");
    out.push_str("PRODID:-//Day0//Calendar//EN\r\n");
    out.push_str("CALSCALE:GREGORIAN\r\n");
    out.push_str("METHOD:PUBLISH\r\n");

    let master_uids: HashMap<&str, String> = events
        .iter()
        .filter(|ev| ev.recurrence_parent_id.is_none())
        .map(|ev| {
            let raw_uid = ev
                .external_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(ev.id.as_str());
            (ev.id.as_str(), normalize_ics_uid(raw_uid, &ev.id))
        })
        .collect();

    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    for ev in events {
        out.push_str("BEGIN:VEVENT\r\n");
        let uid = ev
            .recurrence_parent_id
            .as_deref()
            .and_then(|pid| master_uids.get(pid))
            .cloned()
            .unwrap_or_else(|| {
                let raw_uid = ev
                    .external_id
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(ev.id.as_str());
                normalize_ics_uid(raw_uid, &ev.id)
            });
        out.push_str(&format!("UID:{uid}\r\n"));
        out.push_str(&format!("DTSTAMP:{stamp}\r\n"));
        out.push_str(&format!("SUMMARY:{}\r\n", escape_ics_text(&ev.title)));
        if !ev.notes.trim().is_empty() {
            out.push_str(&format!("DESCRIPTION:{}\r\n", escape_ics_text(&ev.notes)));
        }
        if ev.all_day {
            let end_excl = ev.end_date.max(ev.start_date) + Duration::days(1);
            out.push_str(&format!(
                "DTSTART;VALUE=DATE:{}\r\n",
                ev.start_date.format("%Y%m%d")
            ));
            out.push_str(&format!(
                "DTEND;VALUE=DATE:{}\r\n",
                end_excl.format("%Y%m%d")
            ));
        } else {
            let start_min = ev.start_min.min(23 * 60 + 59);
            let (ed, em) = timed_event_end_date_mins(ev);
            out.push_str(&format!(
                "DTSTART:{}T{:02}{:02}00\r\n",
                ev.start_date.format("%Y%m%d"),
                start_min / 60,
                start_min % 60
            ));
            out.push_str(&format!(
                "DTEND:{}T{:02}{:02}00\r\n",
                ed.format("%Y%m%d"),
                em / 60,
                em % 60
            ));
        }
        if let Some(rrule) = recurrence_to_rrule(ev.recurrence, ev.recurrence_rule.as_ref()) {
            out.push_str(&format!("{rrule}\r\n"));
            if let Some(ex_line) = ev
                .recurrence_rule
                .as_ref()
                .and_then(|r| format_exdate_ics_line(&r.exdates))
            {
                out.push_str(&format!("{ex_line}\r\n"));
            }
        }
        if let Some(orig_d) = ev.original_start_date {
            out.push_str(&format!(
                "RECURRENCE-ID;VALUE=DATE:{}\r\n",
                orig_d.format("%Y%m%d")
            ));
        }
        if ev.striped {
            out.push_str("STATUS:TENTATIVE\r\n");
        }
        out.push_str("END:VEVENT\r\n");
    }

    out.push_str("END:VCALENDAR\r\n");
    out
}

/// 生成符合 RFC 4791 CalDAV `PUT` 要求的单事件 `.ics` 文本（不含 `METHOD` 属性，保留指定 `UID`）。
pub fn export_single_event_to_ics(ev: &CalendarEvent, uid: &str) -> String {
    let mut out = String::with_capacity(420);
    out.push_str("BEGIN:VCALENDAR\r\n");
    out.push_str("VERSION:2.0\r\n");
    out.push_str("PRODID:-//Day0//Calendar//EN\r\n");
    out.push_str("CALSCALE:GREGORIAN\r\n");

    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    out.push_str("BEGIN:VEVENT\r\n");
    out.push_str(&format!("UID:{}\r\n", uid.trim()));
    out.push_str(&format!("DTSTAMP:{stamp}\r\n"));
    out.push_str(&format!("SUMMARY:{}\r\n", escape_ics_text(&ev.title)));
    if !ev.notes.trim().is_empty() {
        out.push_str(&format!("DESCRIPTION:{}\r\n", escape_ics_text(&ev.notes)));
    }
    if ev.all_day {
        let end_excl = ev.end_date.max(ev.start_date) + Duration::days(1);
        out.push_str(&format!(
            "DTSTART;VALUE=DATE:{}\r\n",
            ev.start_date.format("%Y%m%d")
        ));
        out.push_str(&format!(
            "DTEND;VALUE=DATE:{}\r\n",
            end_excl.format("%Y%m%d")
        ));
    } else {
        let (ed, em) = timed_event_end_date_mins(ev);
        let start_utc = local_date_mins_to_ics_utc(ev.start_date, ev.start_min);
        let end_utc = local_date_mins_to_ics_utc(ed, em);
        out.push_str(&format!("DTSTART:{start_utc}\r\n"));
        out.push_str(&format!("DTEND:{end_utc}\r\n"));
    }
    if let Some(rrule) = recurrence_to_rrule(ev.recurrence, ev.recurrence_rule.as_ref()) {
        out.push_str(&format!("{rrule}\r\n"));
        if let Some(ex_line) = ev
            .recurrence_rule
            .as_ref()
            .and_then(|r| format_exdate_ics_line(&r.exdates))
        {
            out.push_str(&format!("{ex_line}\r\n"));
        }
    }
    if let Some(orig_d) = ev.original_start_date {
        out.push_str(&format!(
            "RECURRENCE-ID;VALUE=DATE:{}\r\n",
            orig_d.format("%Y%m%d")
        ));
    }
    if ev.striped {
        out.push_str("STATUS:TENTATIVE\r\n");
    } else {
        out.push_str("STATUS:CONFIRMED\r\n");
    }
    out.push_str("END:VEVENT\r\n");
    out.push_str("END:VCALENDAR\r\n");
    out
}

fn local_date_mins_to_ics_utc(date: NaiveDate, mins: u16) -> String {
    match resolve_local_datetime(date, mins) {
        Some(ldt) => ldt
            .with_timezone(&chrono::Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string(),
        None => {
            let clamped = mins.min(23 * 60 + 59);
            format!(
                "{}T{:02}{:02}00Z",
                date.format("%Y%m%d"),
                clamped / 60,
                clamped % 60
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ics_allday_timed_rrule_tentative_and_exports_roundtrip() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:gcal-uid-1\r\n\
SUMMARY:Planning workshop\r\n\
LOCATION:Room B\r\n\
DESCRIPTION:Q1 goals\\nReview roadmap\r\n\
DTSTART:20261224T140000\r\n\
DTEND:20261224T153000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r\n\
STATUS:TENTATIVE\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:gcal-uid-2\r\n\
SUMMARY:Winter Holiday\r\n\
DTSTART;VALUE=DATE:20261225\r\n\
DTEND;VALUE=DATE:20261228\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:gcal-uid-3\r\n\
SUMMARY:Cancelled Event\r\n\
STATUS:CANCELLED\r\n\
DTSTART:20261226T100000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let events = parse_ics_events(ics, "feed1", CalendarColor::Sky);
        assert_eq!(events.len(), 2);

        let e1 = &events[0];
        assert_eq!(e1.title, "Planning workshop");
        assert_eq!(e1.start_min, 14 * 60);
        assert_eq!(e1.end_min, 15 * 60 + 30);
        assert_eq!(e1.recurrence, Recurrence::Weekdays);
        assert!(e1.striped);
        assert!(e1.notes.contains("Room B"));
        assert_eq!(e1.external_source.as_deref(), Some("ics:feed1"));

        let e2 = &events[1];
        assert!(e2.all_day);
        assert_eq!(e2.start_date, NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        assert_eq!(e2.end_date, NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());

        let exported = export_events_to_ics(&events);
        assert!(exported.contains("SUMMARY:Planning workshop"));
        assert!(exported.contains("DTSTART;VALUE=DATE:20261225"));
        assert!(exported.contains("DTEND;VALUE=DATE:20261228"));
        assert!(exported.contains("STATUS:TENTATIVE"));
    }

    #[test]
    fn parses_and_serializes_google_calendar_api_v3_events() {
        let json_str = r#"{
            "items": [
                {
                    "id": "abc123",
                    "status": "confirmed",
                    "summary": "Seattle lunch",
                    "location": "Pike Place",
                    "colorId": "2",
                    "start": { "dateTime": "2026-12-24T12:30:00+08:00" },
                    "end": { "dateTime": "2026-12-24T13:30:00+08:00" },
                    "recurrence": ["RRULE:FREQ=WEEKLY"]
                },
                {
                    "id": "del999",
                    "status": "cancelled"
                }
            ]
        }"#;
        let batch = parse_gcal_events_list(json_str, "gcal:primary").expect("parse");
        assert_eq!(batch.upserts.len(), 1);
        assert_eq!(batch.cancelled_external_ids, vec!["del999"]);
        let ev = &batch.upserts[0];
        assert_eq!(ev.title, "Seattle lunch");
        assert_eq!(ev.color, CalendarColor::Mint);
        assert_eq!(ev.recurrence, Recurrence::Weekly);
        assert_eq!(ev.external_id.as_deref(), Some("abc123"));

        let payload = event_to_gcal_payload(ev);
        assert_eq!(payload["summary"], "Seattle lunch");
        assert_eq!(payload["colorId"], "2");
        assert!(payload["start"]["dateTime"].as_str().is_some());
        assert!(payload["start"]["timeZone"].as_str().is_some());
        assert!(payload["end"]["timeZone"].as_str().is_some());
    }

    #[test]
    fn oauth_connected_requires_enabled_and_secret() {
        let mut cfg = GoogleCalendarConfig {
            client_id: "cid".into(),
            refresh_token: "rt".into(),
            ..Default::default()
        };
        assert!(!cfg.is_oauth_connected());
        cfg.client_secret = "sec".into();
        assert!(!cfg.is_oauth_connected());
        cfg.enabled = true;
        assert!(cfg.is_oauth_connected());
    }

    #[test]
    fn ics_duration_overnight_uid_normalization_and_completeness() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:dur-1\r\n\
SUMMARY:Workshop\r\n\
DTSTART:20261224T090000\r\n\
DURATION:PT1H30M\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:dur-allday\r\n\
SUMMARY:Conference\r\n\
DTSTART;VALUE=DATE:20261225\r\n\
DURATION:P2D\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:overnight-long\r\n\
SUMMARY:Night Shift\r\n\
DTSTART:20261226T220000\r\n\
DTEND:20261227T080000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        assert!(is_ics_complete(ics));
        assert!(!is_ics_complete("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n"));

        let events = parse_ics_events(ics, "f1", CalendarColor::Sky);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].end_min, 10 * 60 + 30);
        assert!(events[1].all_day);
        assert_eq!(events[1].end_date, NaiveDate::from_ymd_opt(2026, 12, 26).unwrap());
        // Overnight past 04:00 must keep real end_date/end_min instead of truncating to 1 hour
        assert_eq!(events[2].end_date, NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
        assert_eq!(events[2].end_min, 8 * 60);

        let mut e_at = events[0].clone();
        e_at.external_id = Some("abc@google.com".into());
        let mut e_path = events[0].clone();
        e_path.external_id = Some("/123/calendars/home/APPLE-UID.ics".into());
        e_path.start_min = 24 * 60;
        let exported = export_events_to_ics(&[e_at, e_path]);
        assert!(exported.contains("UID:abc@google.com\r\n"));
        assert!(exported.contains("UID:APPLE-UID@day0.local\r\n"));
        assert!(!exported.contains("T240000"));
    }

    #[test]
    fn non_ascii_ics_datetime_does_not_panic_and_multiday_and_complex_rrule_handled() {
        // 1. Non-ASCII DTSTART/DTEND must not panic on byte slice boundaries
        let bad_ics = "\
BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:non-ascii-dt\r\n\
SUMMARY:Bad Date\r\n\
DTSTART:2026年12月24日T150000Z\r\n\
DTEND:2026年12月24日T160000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
        assert!(parse_ics_events(bad_ics, "f", CalendarColor::Sky).is_empty());

        // 2. Multi-day / overnight timed events preserve exact end_date & end_min across all exporters
        let overnight = CalendarEvent {
            id: "ev-night".into(),
            title: "Night Shift".into(),
            notes: String::new(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 27).unwrap(),
            all_day: false,
            start_min: 22 * 60,
            end_min: 8 * 60,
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
        let payload = event_to_gcal_payload(&overnight);
        assert!(payload["end"]["dateTime"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-27T08:00:00"));
        let ics_multi = export_events_to_ics(std::slice::from_ref(&overnight));
        assert!(ics_multi.contains("DTSTART:20261226T220000\r\n"));
        assert!(ics_multi.contains("DTEND:20261227T080000\r\n"));
        let single_ics = export_single_event_to_ics(&overnight, "uid-night");
        let reparsed = parse_ics_events(&single_ics, "rt", CalendarColor::Sky);
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed[0].end_date, overnight.end_date);
        assert_eq!(reparsed[0].end_min, overnight.end_min);

        // 3. Full RFC 5545 RRULE parsing (FREQ=YEARLY, INTERVAL, multi-BYDAY, ordinal BYDAY, UNTIL, COUNT)
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(); // Thursday, 24th
        assert_eq!(parse_rrule_full("RRULE:FREQ=DAILY", thu), (Recurrence::Daily, None));
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=DAILY;INTERVAL=1", thu),
            (Recurrence::Daily, None)
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=DAILY;INTERVAL=2", thu),
            (
                Recurrence::Daily,
                Some(RecurrenceRule {
                    interval: 2,
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=DAILY;COUNT=5", thu),
            (
                Recurrence::Daily,
                Some(RecurrenceRule {
                    end: RecurrenceEnd::Count(5),
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=WEEKLY;UNTIL=20261231T235959Z", thu),
            (
                Recurrence::Weekly,
                Some(RecurrenceRule {
                    end: RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR", thu),
            (
                Recurrence::Weekly,
                Some(RecurrenceRule {
                    by_weekdays: (1 << 0) | (1 << 2) | (1 << 4),
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", thu),
            (Recurrence::Weekdays, None)
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=WEEKLY;WKST=SU", thu),
            (Recurrence::Weekly, None)
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=WEEKLY;WKST=SU;BYDAY=TH", thu),
            (Recurrence::Weekly, None)
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=MONTHLY;BYMONTHDAY=24", thu),
            (Recurrence::Monthly, None)
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=MONTHLY;BYDAY=2TU", thu),
            (
                Recurrence::Monthly,
                Some(RecurrenceRule {
                    monthly_mode: MonthlyRuleMode::NthWeekday { nth: 2, weekday: 1 },
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=MONTHLY;INTERVAL=2;BYDAY=-1FR;COUNT=6", thu),
            (
                Recurrence::Monthly,
                Some(RecurrenceRule {
                    interval: 2,
                    monthly_mode: MonthlyRuleMode::NthWeekday {
                        nth: -1,
                        weekday: 4,
                    },
                    end: RecurrenceEnd::Count(6),
                    ..Default::default()
                })
            )
        );
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=YEARLY;INTERVAL=2", thu),
            (
                Recurrence::Yearly,
                Some(RecurrenceRule {
                    interval: 2,
                    ..Default::default()
                })
            )
        );
        // Unsupported BYSETPOS still safely downgrades to Recurrence::None
        assert_eq!(
            parse_rrule_full("RRULE:FREQ=MONTHLY;BYDAY=MO;BYSETPOS=1", thu),
            (Recurrence::None, None)
        );
    }

    #[test]
    fn ics_full_rrule_exdate_and_recurrence_id_roundtrip() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:series-adv-1@day0.local\r\n\
SUMMARY:Biweekly Sync\r\n\
DTSTART:20261201T100000\r\n\
DTEND:20261201T110000\r\n\
RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;UNTIL=20270331\r\n\
EXDATE;VALUE=DATE:20261203,20261217\r\n\
EXDATE;TZID=Asia/Shanghai:20261231T100000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:series-adv-1@day0.local\r\n\
RECURRENCE-ID;VALUE=DATE:20261203\r\n\
SUMMARY:Biweekly Sync (Moved)\r\n\
DTSTART:20261204T150000\r\n\
DTEND:20261204T160000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:yearly-1@day0.local\r\n\
SUMMARY:Annual Review\r\n\
DTSTART;VALUE=DATE:20260615\r\n\
DTEND;VALUE=DATE:20260616\r\n\
RRULE:FREQ=YEARLY;COUNT=5\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let events = parse_ics_events(ics, "adv", CalendarColor::Sky);
        assert_eq!(events.len(), 3);
        let master = &events[0];
        let exc = &events[1];
        let yearly = &events[2];

        assert_eq!(master.recurrence, Recurrence::Weekly);
        let m_rule = master.recurrence_rule.as_ref().expect("rule parsed");
        assert_eq!(m_rule.interval, 2);
        assert_eq!(m_rule.by_weekdays, (1 << 1) | (1 << 3));
        assert_eq!(
            m_rule.end,
            RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2027, 3, 31).unwrap())
        );
        assert_eq!(
            m_rule.exdates,
            vec![
                NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            ]
        );

        assert_ne!(exc.id, master.id);
        assert_eq!(exc.recurrence_parent_id.as_deref(), Some(master.id.as_str()));
        assert_eq!(
            exc.original_start_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 3).unwrap())
        );

        assert_eq!(yearly.recurrence, Recurrence::Yearly);
        assert_eq!(
            yearly.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Count(5)
        );

        // Export and re-parse -> lossless roundtrip!
        let exported = export_events_to_ics(&events);
        assert!(exported.contains("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;UNTIL=20270331\r\n"));
        assert!(exported.contains("EXDATE;VALUE=DATE:20261203,20261217,20261231\r\n"));
        assert!(exported.contains("RECURRENCE-ID;VALUE=DATE:20261203\r\n"));
        assert!(exported.contains("RRULE:FREQ=YEARLY;COUNT=5\r\n"));

        let reparsed = parse_ics_events(&exported, "adv", CalendarColor::Sky);
        assert_eq!(reparsed.len(), 3);
        assert_eq!(reparsed[0].recurrence, master.recurrence);
        assert_eq!(reparsed[0].recurrence_rule, master.recurrence_rule);
        assert_eq!(reparsed[1].original_start_date, exc.original_start_date);
        assert_eq!(reparsed[2].recurrence, yearly.recurrence);
        assert_eq!(reparsed[2].recurrence_rule, yearly.recurrence_rule);
    }

    #[test]
    fn ics_import_recurrence_id_without_exdate_merges_implicit_exdate_and_local_exception_shares_uid()
    {
        // 1. Import ICS with RECURRENCE-ID override (even appearing BEFORE master) and NO explicit EXDATE
        let ics_no_exdate = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:no-exdate-series@example.com\r\n\
RECURRENCE-ID;VALUE=DATE:20261203\r\n\
SUMMARY:Standup (Moved)\r\n\
DTSTART:20261203T150000\r\n\
DTEND:20261203T153000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:no-exdate-series@example.com\r\n\
SUMMARY:Standup\r\n\
DTSTART:20261201T090000\r\n\
DTEND:20261201T093000\r\n\
RRULE:FREQ=DAILY;COUNT=5\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let parsed = parse_ics_events(ics_no_exdate, "imp", CalendarColor::Sky);
        assert_eq!(parsed.len(), 2);
        let exc = &parsed[0];
        let master = &parsed[1];
        let dec3 = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(exc.recurrence_parent_id.as_deref(), Some(master.id.as_str()));
        assert_eq!(
            master.recurrence_rule.as_ref().unwrap().exdates,
            vec![dec3]
        );
        assert!(!master.matches_occurrence(dec3));

        // 2. Local master + local exception (external_id = None) share master's UID on ICS export
        //    and round-trip cleanly with parent linkage intact!
        let dec1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let dec2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let local_master = CalendarEvent {
            id: "ev-local-master".into(),
            title: "Daily Review".into(),
            notes: String::new(),
            start_date: dec1,
            end_date: dec1,
            all_day: false,
            start_min: 10 * 60,
            end_min: 10 * 60 + 30,
            color: CalendarColor::Mint,
            recurrence: Recurrence::Daily,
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
            recurrence_rule: Some(RecurrenceRule {
                exdates: vec![dec2],
                ..Default::default()
            }),
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let local_exc = CalendarEvent {
            id: "ev-local-exc".into(),
            title: "Daily Review (Rescheduled)".into(),
            notes: String::new(),
            start_date: dec2,
            end_date: dec2,
            all_day: false,
            start_min: 16 * 60,
            end_min: 16 * 60 + 30,
            color: CalendarColor::Mint,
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
            recurrence_parent_id: Some("ev-local-master".into()),
            original_start_date: Some(dec2),
        };

        let exported = export_events_to_ics(&[local_master, local_exc]);
        assert_eq!(exported.matches("UID:ev-local-master@day0.local\r\n").count(), 2);
        assert!(!exported.contains("UID:ev-local-exc@day0.local"));

        let roundtrip = parse_ics_events(&exported, "rt-local", CalendarColor::Mint);
        assert_eq!(roundtrip.len(), 2);
        assert_eq!(
            roundtrip[1].recurrence_parent_id.as_deref(),
            Some(roundtrip[0].id.as_str())
        );
        assert_eq!(roundtrip[1].original_start_date, Some(dec2));
    }
}
