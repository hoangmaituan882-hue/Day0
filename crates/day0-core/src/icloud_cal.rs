use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub use crate::google_cal::is_ics_complete;
use crate::google_cal::{
    export_single_event_to_ics, parse_ics_events_with_source, stable_external_event_id,
};
use crate::model::{CalendarColor, CalendarEvent};

/// 单个苹果 iCloud 日历集合配置（通过 CalDAV 自动发现）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ICloudCalendarItem {
    pub href: String,
    pub name: String,
    pub color: CalendarColor,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// 苹果 iCloud CalDAV 双向同步持久化配置（保存于 SQLite `kv` 表 `icloud_cal_cfg` 键）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ICloudCalendarConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub apple_id: String,
    #[serde(default)]
    pub app_password: String,
    /// 重定向后的分片根域名，例如 `https://p64-caldav.icloud.com`
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub principal_href: String,
    #[serde(default)]
    pub calendar_home_href: String,
    /// 新建本地日程默认写入的苹果日历 `href`
    #[serde(default)]
    pub default_write_href: String,
    #[serde(default)]
    pub calendars: Vec<ICloudCalendarItem>,
}

impl Default for ICloudCalendarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            apple_id: String::new(),
            app_password: String::new(),
            base_url: "https://caldav.icloud.com".to_string(),
            principal_href: String::new(),
            calendar_home_href: String::new(),
            default_write_href: String::new(),
            calendars: Vec::new(),
        }
    }
}

impl ICloudCalendarConfig {
    pub fn is_connected(&self) -> bool {
        self.enabled
            && !self.apple_id.trim().is_empty()
            && !self.app_password.trim().is_empty()
            && !self.calendars.is_empty()
    }

    pub fn has_enabled_calendars(&self) -> bool {
        self.is_connected() && self.calendars.iter().any(|c| c.enabled)
    }

    pub fn write_calendar_href(&self) -> Option<&str> {
        if !self.is_connected() {
            return None;
        }
        if !self.default_write_href.is_empty()
            && self
                .calendars
                .iter()
                .any(|c| c.enabled && c.href == self.default_write_href)
        {
            return Some(self.default_write_href.as_str());
        }
        self.calendars
            .iter()
            .find(|c| c.enabled)
            .map(|c| c.href.as_str())
    }
}

pub fn icloud_source_tag(cal_href: &str) -> String {
    format!("icloud:{cal_href}")
}

/// 将相对或绝对 CalDAV `href` 拼接为完整的 `https://...` URL。
pub fn resolve_caldav_href(base_url: &str, href: &str) -> String {
    let h = href.trim();
    if h.starts_with("https://") || h.starts_with("http://") {
        return h.to_string();
    }
    let origin = extract_origin(base_url);
    if h.starts_with('/') {
        format!("{origin}{h}")
    } else {
        format!("{origin}/{h}")
    }
}

/// 从任意 URL 中提取 `scheme://host[:port]`。
pub fn extract_origin(url: &str) -> String {
    let trimmed = url.trim();
    let Some(scheme_end) = trimmed.find("://") else {
        return "https://caldav.icloud.com".to_string();
    };
    let rest = &trimmed[scheme_end + 3..];
    match rest.find('/') {
        Some(idx) => trimmed[..scheme_end + 3 + idx].to_string(),
        None => trimmed.to_string(),
    }
}

/// 检查 CalDAV `REPORT` XML 响应是否包含完整的闭合 `multistatus>` 标签（大小写与命名空间前缀无关）。
pub fn is_caldav_multistatus_complete(xml: &str) -> bool {
    let lower = xml.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find("</") {
        let start = search + rel + 2;
        let mut end = start;
        while end < bytes.len() && !matches!(bytes[end], b'>' | b' ' | b'\t' | b'\r' | b'\n') {
            end += 1;
        }
        let tag = &lower[start..end];
        if local_tag_name(tag) == "multistatus" {
            let mut g = end;
            while g < bytes.len() && matches!(bytes[g], b' ' | b'\t' | b'\r' | b'\n') {
                g += 1;
            }
            if g < bytes.len() && bytes[g] == b'>' {
                return true;
            }
        }
        search = start;
    }
    false
}

/// 生成 CalDAV `PROPFIND` 请求体：查询当前用户 Principal 路径。
pub fn xml_propfind_principal() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:propfind xmlns:D=\"DAV:\">\
<D:prop><D:current-user-principal/></D:prop>\
</D:propfind>"
}

/// 生成 CalDAV `PROPFIND` 请求体：查询日历主目录 `calendar-home-set`。
pub fn xml_propfind_calendar_home() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:propfind xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:prop><C:calendar-home-set/></D:prop>\
</D:propfind>"
}

/// 生成 CalDAV `PROPFIND`（`Depth: 1`）请求体：列出用户所有日历集合及名称/颜色/支持组件。
pub fn xml_propfind_calendars() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<D:propfind xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\" xmlns:A=\"http://apple.com/ns/ical/\">\
<D:prop>\
<D:resourcetype/>\
<D:displayname/>\
<A:calendar-color/>\
<C:supported-calendar-component-set/>\
</D:prop>\
</D:propfind>"
}

/// 生成 CalDAV `REPORT` (`calendar-query`) 请求体：拉取指定时间窗内的所有 `VEVENT` 原文。
pub fn xml_report_events_range(start_date: NaiveDate, end_date: NaiveDate) -> String {
    let s = format!("{}T000000Z", start_date.format("%Y%m%d"));
    let e = format!("{}T235959Z", end_date.format("%Y%m%d"));
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<C:calendar-query xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
<D:prop><D:getetag/><C:calendar-data/></D:prop>\
<C:filter><C:comp-filter name=\"VCALENDAR\">\
<C:comp-filter name=\"VEVENT\">\
<C:time-range start=\"{s}\" end=\"{e}\"/>\
</C:comp-filter></C:comp-filter></C:filter>\
</C:calendar-query>"
    )
}

/// 从 `PROPFIND` 响应 XML 中提取 `current-user-principal` 内的 `<href>`。
pub fn parse_current_user_principal(xml: &str) -> Option<String> {
    let block = extract_tag_inner(xml, "current-user-principal")?;
    extract_tag_inner(block, "href")
        .map(xml_unescape)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 从 `PROPFIND` 响应 XML 中提取 `calendar-home-set` 内的 `<href>`。
pub fn parse_calendar_home_set(xml: &str) -> Option<String> {
    let block = extract_tag_inner(xml, "calendar-home-set")?;
    extract_tag_inner(block, "href")
        .map(xml_unescape)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 解析 `calendar-home-set` 下的 `PROPFIND (Depth: 1)` 响应，仅保留支持 `VEVENT` 的日历集合。
pub fn parse_icloud_calendars_list(xml: &str) -> Vec<ICloudCalendarItem> {
    let mut out = Vec::new();
    for resp in extract_all_tag_inners(xml, "response") {
        let Some(href_raw) = extract_tag_inner(resp, "href") else {
            continue;
        };
        let href = xml_unescape(href_raw).trim().to_string();
        if href.is_empty() {
            continue;
        }
        let Some(rt) = extract_tag_inner(resp, "resourcetype") else {
            continue;
        };
        // 必须是 CalDAV calendar 集合，排除普通目录、收件箱、提醒事项列表
        if !has_tag_named(rt, "calendar")
            || has_tag_named(rt, "schedule-inbox")
            || has_tag_named(rt, "schedule-outbox")
        {
            continue;
        }
        // 若声明了 supported-calendar-component-set，必须支持 VEVENT（过滤苹果提醒事项 VTODO 列表）
        if let Some(comp_set) = extract_tag_inner(resp, "supported-calendar-component-set") {
            let up = comp_set.to_uppercase();
            if up.contains("NAME=") && !up.contains("VEVENT") {
                continue;
            }
        }
        let name = extract_tag_inner(resp, "displayname")
            .map(xml_unescape)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "iCloud".to_string());
        let color = extract_tag_inner(resp, "calendar-color")
            .map(xml_unescape)
            .map(|s| icloud_hex_color_to_day0(&s))
            .unwrap_or(CalendarColor::Sky);

        out.push(ICloudCalendarItem {
            href,
            name,
            color,
            enabled: true,
        });
    }
    out
}

/// 解析 CalDAV `REPORT` 响应 XML，将每个资源的 `<href>` 与 `<calendar-data>` 转为 Day0 日程。
/// 每个事件的 `external_id` 保存精确资源 `href`，确保后续修改 (`PUT`) 与删除 (`DELETE`) 零重复精准命中。
pub fn parse_caldav_report_events(
    xml: &str,
    cal_href: &str,
    default_color: CalendarColor,
) -> Vec<CalendarEvent> {
    let source_tag = icloud_source_tag(cal_href);
    let mut out = Vec::new();
    for resp in extract_all_tag_inners(xml, "response") {
        let Some(res_href_raw) = extract_tag_inner(resp, "href") else {
            continue;
        };
        let res_href = xml_unescape(res_href_raw).trim().to_string();
        if res_href.is_empty() {
            continue;
        }
        let Some(cal_data_raw) = extract_tag_inner(resp, "calendar-data") else {
            continue;
        };
        let ics_text = xml_unescape(strip_cdata(cal_data_raw));
        let mut parsed = parse_ics_events_with_source(&ics_text, &source_tag, default_color);
        if parsed.len() == 1 {
            let mut ev = parsed.pop().unwrap();
            ev.id = stable_external_event_id(&source_tag, &res_href);
            ev.external_source = Some(source_tag.clone());
            ev.external_id = Some(res_href);
            // Single-VEVENT CalDAV resource cannot contain both an override and its master;
            // clear any UID-based parent reference so it never dangles after href ID hashing.
            ev.recurrence_parent_id = None;
            ev.original_start_date = None;
            out.push(ev);
        } else if parsed.len() > 1 {
            let mut id_remap: HashMap<String, String> = HashMap::with_capacity(parsed.len());
            let mut batch: Vec<CalendarEvent> = Vec::with_capacity(parsed.len());
            for (idx, mut ev) in parsed.into_iter().enumerate() {
                let old_id = ev.id.clone();
                let key = format!("{res_href}#{idx}");
                let new_id = stable_external_event_id(&source_tag, &key);
                id_remap.insert(old_id, new_id.clone());
                ev.id = new_id;
                ev.external_source = Some(source_tag.clone());
                ev.external_id = Some(key);
                batch.push(ev);
            }
            for ev in &mut batch {
                if let Some(pid) = ev.recurrence_parent_id.as_deref() {
                    if let Some(mapped) = id_remap.get(pid)
                        && mapped != &ev.id
                    {
                        ev.recurrence_parent_id = Some(mapped.clone());
                    } else {
                        ev.recurrence_parent_id = None;
                        ev.original_start_date = None;
                    }
                }
            }
            out.extend(batch);
        }
    }
    out
}

/// 从资源 `href`（如 `/123/calendars/home/ABC-123.ics`）推导稳定的 VEVENT `UID`。
pub fn uid_from_caldav_href(href: &str, fallback_local_id: &str) -> String {
    let clean = href.split('#').next().unwrap_or(href);
    let stem = clean
        .rsplit('/')
        .next()
        .unwrap_or("")
        .strip_suffix(".ics")
        .unwrap_or("")
        .trim();
    if !stem.is_empty() {
        stem.to_string()
    } else {
        format!("day0-{fallback_local_id}")
    }
}

/// 生成待 `PUT` 到苹果 iCloud CalDAV 服务器的单事件 `.ics` 内容与目标资源路径 `(resource_href, ics_body)`。
pub fn build_icloud_put_payload(
    cal_href: &str,
    ev: &CalendarEvent,
) -> (String, String) {
    let existing_href = ev
        .external_source
        .as_deref()
        .is_some_and(|s| s.starts_with("icloud:"))
        .then_some(ev.external_id.as_deref())
        .flatten()
        .map(|h| h.split('#').next().unwrap_or(h))
        .filter(|h| !h.is_empty() && h.ends_with(".ics"));

    let (resource_href, uid) = if let Some(h) = existing_href {
        (h.to_string(), uid_from_caldav_href(h, &ev.id))
    } else {
        let uid = format!("day0-{}", ev.id);
        let dir = if cal_href.ends_with('/') {
            cal_href.to_string()
        } else {
            format!("{cal_href}/")
        };
        (format!("{dir}{uid}.ics"), uid)
    };
    let ics = export_single_event_to_ics(ev, &uid);
    (resource_href, ics)
}

/// 将苹果日历 HEX 颜色（如 `#FF2D55FF`、`#0E61B9`）按 RGB 欧氏距离映射为最接近的 Day0 语义色。
pub fn icloud_hex_color_to_day0(raw: &str) -> CalendarColor {
    let hex = raw.trim().trim_start_matches('#');
    if !hex.is_ascii() || hex.len() < 6 {
        return CalendarColor::Sky;
    }
    let (Some(rs), Some(gs), Some(bs)) = (hex.get(0..2), hex.get(2..4), hex.get(4..6)) else {
        return CalendarColor::Sky;
    };
    let Ok(r) = u8::from_str_radix(rs, 16) else {
        return CalendarColor::Sky;
    };
    let Ok(g) = u8::from_str_radix(gs, 16) else {
        return CalendarColor::Sky;
    };
    let Ok(b) = u8::from_str_radix(bs, 16) else {
        return CalendarColor::Sky;
    };
    let anchors: [(CalendarColor, (i32, i32, i32)); 10] = [
        (CalendarColor::Coral, (255, 59, 48)),
        (CalendarColor::Amber, (255, 149, 0)),
        (CalendarColor::Sun, (255, 204, 0)),
        (CalendarColor::Mint, (52, 199, 89)),
        (CalendarColor::Teal, (48, 176, 199)),
        (CalendarColor::Sky, (0, 122, 255)),
        (CalendarColor::Lavender, (175, 82, 222)),
        (CalendarColor::Rose, (255, 45, 85)),
        (CalendarColor::Mocha, (162, 132, 94)),
        (CalendarColor::Slate, (142, 142, 147)),
    ];
    anchors
        .into_iter()
        .min_by_key(|(_, (ar, ag, ab))| {
            let dr = r as i32 - ar;
            let dg = g as i32 - ag;
            let db = b as i32 - ab;
            dr * dr + dg * dg + db * db
        })
        .map(|(c, _)| c)
        .unwrap_or(CalendarColor::Sky)
}

// ───────────────────────── 轻量无命名空间依赖 XML 解析工具 ─────────────────────────

fn strip_cdata(s: &str) -> &str {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("<![CDATA[")
        && let Some(inner) = rest.strip_suffix("]]>") {
            return inner;
        }
    s
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let decoded = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn local_tag_name(raw_name: &str) -> &str {
    raw_name.rsplit(':').next().unwrap_or(raw_name)
}

/// 检查 XML 片段中是否存在任意命名空间前缀的 `<*:target>` 或 `<*:target/>` 标签。
fn has_tag_named(xml: &str, target: &str) -> bool {
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let start = i + 1;
            if start < bytes.len() && bytes[start] != b'/' && bytes[start] != b'?' && bytes[start] != b'!' {
                let mut end = start;
                while end < bytes.len()
                    && !matches!(bytes[end], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
                {
                    end += 1;
                }
                if local_tag_name(&xml[start..end]).eq_ignore_ascii_case(target) {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// 提取首个匹配局部标签名（忽略命名空间前缀）的内部切片。
fn extract_tag_inner<'a>(xml: &'a str, target: &str) -> Option<&'a str> {
    extract_all_tag_inners(xml, target).into_iter().next()
}

/// 提取全部匹配局部标签名（忽略命名空间前缀、支持同名嵌套）的内部切片。
fn extract_all_tag_inners<'a>(xml: &'a str, target: &str) -> Vec<&'a str> {
    let bytes = xml.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<![CDATA[") {
            if let Some(end) = xml[i + 9..].find("]]>") {
                i = i + 9 + end + 3;
                continue;
            }
            break;
        }
        let Some(gt_rel) = xml[i..].find('>') else {
            break;
        };
        let tag_end = i + gt_rel;
        let tag_body = xml[i + 1..tag_end].trim();
        if tag_body.is_empty()
            || tag_body.starts_with('/')
            || tag_body.starts_with('?')
            || tag_body.starts_with('!')
        {
            i = tag_end + 1;
            continue;
        }
        let self_closing = tag_body.ends_with('/');
        let name_tok = tag_body
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        if !local_tag_name(name_tok).eq_ignore_ascii_case(target) {
            i = tag_end + 1;
            continue;
        }
        if self_closing {
            i = tag_end + 1;
            continue;
        }

        // 找到对应的闭合标签（处理嵌套与 CDATA）
        let inner_start = tag_end + 1;
        let mut depth = 1usize;
        let mut j = inner_start;
        let mut matched_end = None;
        while j < bytes.len() {
            if bytes[j] != b'<' {
                j += 1;
                continue;
            }
            if xml[j..].starts_with("<![CDATA[") {
                if let Some(end) = xml[j + 9..].find("]]>") {
                    j = j + 9 + end + 3;
                    continue;
                }
                break;
            }
            let Some(rel) = xml[j..].find('>') else {
                break;
            };
            let close_gt = j + rel;
            let body = xml[j + 1..close_gt].trim();
            if let Some(close_name) = body.strip_prefix('/') {
                let cn = close_name.split_whitespace().next().unwrap_or("");
                if local_tag_name(cn).eq_ignore_ascii_case(target) {
                    depth -= 1;
                    if depth == 0 {
                        matched_end = Some((j, close_gt + 1));
                        break;
                    }
                }
            } else if !body.starts_with('?') && !body.starts_with('!') && !body.ends_with('/') {
                let on = body.split_whitespace().next().unwrap_or("");
                if local_tag_name(on).eq_ignore_ascii_case(target) {
                    depth += 1;
                }
            }
            j = close_gt + 1;
        }

        if let Some((inner_end, next_i)) = matched_end {
            out.push(&xml[inner_start..inner_end]);
            i = next_i;
        } else {
            i = tag_end + 1;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PrepKind, Recurrence};

    #[test]
    fn parses_icloud_discovery_calendars_and_filters_reminders() {
        let principal_xml = r#"<multistatus xmlns="DAV:"><response><propstat><prop><current-user-principal><href>/123456/principal/</href></current-user-principal></prop></propstat></response></multistatus>"#;
        assert_eq!(
            parse_current_user_principal(principal_xml).as_deref(),
            Some("/123456/principal/")
        );

        let home_xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:propstat><d:prop><c:calendar-home-set><d:href>https://p64-caldav.icloud.com/123456/calendars/</d:href></c:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>"#;
        assert_eq!(
            parse_calendar_home_set(home_xml).as_deref(),
            Some("https://p64-caldav.icloud.com/123456/calendars/")
        );

        let list_xml = r#"
        <multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:A="http://apple.com/ns/ical/">
          <response>
            <href>/123456/calendars/home/</href>
            <propstat><prop>
              <resourcetype><collection/><C:calendar/></resourcetype>
              <displayname>个人</displayname>
              <A:calendar-color>#007AFFFF</A:calendar-color>
              <C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set>
            </prop></propstat>
          </response>
          <response>
            <href>/123456/calendars/tasks/</href>
            <propstat><prop>
              <resourcetype><collection/><C:calendar/></resourcetype>
              <displayname>提醒事项</displayname>
              <C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set>
            </prop></propstat>
          </response>
          <response>
            <href>/123456/calendars/work/</href>
            <propstat><prop>
              <resourcetype><collection/><C:calendar/></resourcetype>
              <displayname>工作</displayname>
              <A:calendar-color>#34C759FF</A:calendar-color>
              <C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set>
            </prop></propstat>
          </response>
        </multistatus>"#;

        let cals = parse_icloud_calendars_list(list_xml);
        assert_eq!(cals.len(), 2);
        assert_eq!(cals[0].name, "个人");
        assert_eq!(cals[0].color, CalendarColor::Sky);
        assert_eq!(cals[1].name, "工作");
        assert_eq!(cals[1].color, CalendarColor::Mint);
    }

    #[test]
    fn parses_caldav_report_skips_valarm_and_builds_put_payload() {
        let report_xml = r#"
        <multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
          <response>
            <href>/123456/calendars/home/APPLE-EVT-1.ics</href>
            <propstat><prop>
              <C:calendar-data>BEGIN:VCALENDAR&#13;
VERSION:2.0&#13;
BEGIN:VEVENT&#13;
UID:APPLE-EVT-1&#13;
SUMMARY:Apple Design Review&#13;
DESCRIPTION:Review liquid glass&#13;
DTSTART:20261224T100000&#13;
DTEND:20261224T113000&#13;
BEGIN:VALARM&#13;
ACTION:DISPLAY&#13;
DESCRIPTION:This alarm must not overwrite notes&#13;
SUMMARY:Alarm Summary&#13;
TRIGGER:-PT15M&#13;
END:VALARM&#13;
END:VEVENT&#13;
END:VCALENDAR</C:calendar-data>
            </prop></propstat>
          </response>
        </multistatus>"#;

        let events = parse_caldav_report_events(
            report_xml,
            "/123456/calendars/home/",
            CalendarColor::Sky,
        );
        assert_eq!(events.len(), 1);
        let ev = &events[0];
        assert_eq!(ev.title, "Apple Design Review");
        assert_eq!(ev.notes, "Review liquid glass");
        assert_eq!(ev.start_min, 10 * 60);
        assert_eq!(ev.end_min, 11 * 60 + 30);
        assert_eq!(
            ev.external_source.as_deref(),
            Some("icloud:/123456/calendars/home/")
        );
        assert_eq!(
            ev.external_id.as_deref(),
            Some("/123456/calendars/home/APPLE-EVT-1.ics")
        );

        let (href, ics) = build_icloud_put_payload("/123456/calendars/home/", ev);
        assert_eq!(href, "/123456/calendars/home/APPLE-EVT-1.ics");
        assert!(ics.contains("UID:APPLE-EVT-1"));
        assert!(!ics.contains("METHOD:PUBLISH"));

        let new_local = CalendarEvent {
            id: "ev-local-99".to_string(),
            title: "晚餐".to_string(),
            notes: String::new(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            all_day: false,
            start_min: 19 * 60,
            end_min: 20 * 60,
            color: CalendarColor::Amber,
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
        let (new_href, new_ics) = build_icloud_put_payload("/123456/calendars/home/", &new_local);
        assert_eq!(new_href, "/123456/calendars/home/day0-ev-local-99.ics");
        assert!(new_ics.contains("UID:day0-ev-local-99"));
    }

    #[test]
    fn checks_caldav_multistatus_completeness() {
        assert!(is_caldav_multistatus_complete("<d:multistatus></d:multistatus>"));
        assert!(is_caldav_multistatus_complete("<MULTISTATUS></MULTISTATUS >"));
        assert!(is_caldav_multistatus_complete("<multistatus></multistatus>"));
        assert!(!is_caldav_multistatus_complete("<d:multistatus><d:response>"));
        assert!(!is_caldav_multistatus_complete("<x></foo-multistatus>"));
    }

    #[test]
    fn icloud_hex_color_handles_non_ascii_without_panic() {
        assert_eq!(icloud_hex_color_to_day0("#红色颜色"), CalendarColor::Sky);
        assert_eq!(icloud_hex_color_to_day0("#🌈🎨"), CalendarColor::Sky);
        assert_eq!(icloud_hex_color_to_day0("#FF3B30FF"), CalendarColor::Coral);
    }

    #[test]
    fn caldav_multi_vevent_remaps_recurrence_parent_id_and_clears_unmapped() {
        let report_xml = r#"
        <multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
          <response>
            <href>/123456/calendars/home/APPLE-SERIES.ics</href>
            <propstat><prop>
              <C:calendar-data>BEGIN:VCALENDAR&#13;
VERSION:2.0&#13;
BEGIN:VEVENT&#13;
UID:APPLE-SERIES&#13;
SUMMARY:Weekly Sync&#13;
DTSTART:20261201T100000&#13;
DTEND:20261201T110000&#13;
RRULE:FREQ=WEEKLY&#13;
END:VEVENT&#13;
BEGIN:VEVENT&#13;
UID:APPLE-SERIES&#13;
RECURRENCE-ID;VALUE=DATE:20261208&#13;
SUMMARY:Weekly Sync (Moved)&#13;
DTSTART:20261209T150000&#13;
DTEND:20261209T160000&#13;
END:VEVENT&#13;
BEGIN:VEVENT&#13;
UID:ORPHAN-SERIES&#13;
RECURRENCE-ID;VALUE=DATE:20261210&#13;
SUMMARY:Orphan Override&#13;
DTSTART:20261210T120000&#13;
DTEND:20261210T130000&#13;
END:VEVENT&#13;
END:VCALENDAR</C:calendar-data>
            </prop></propstat>
          </response>
        </multistatus>"#;

        let events = parse_caldav_report_events(
            report_xml,
            "/123456/calendars/home/",
            CalendarColor::Sky,
        );
        assert_eq!(events.len(), 3);
        let master = &events[0];
        let moved = &events[1];
        let orphan = &events[2];

        assert_eq!(master.title, "Weekly Sync");
        assert_eq!(moved.recurrence_parent_id.as_deref(), Some(master.id.as_str()));
        assert_eq!(
            moved.original_start_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 8).unwrap())
        );
        assert!(!master.matches_occurrence(NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()));

        // Unmapped parent pointer is cleared cleanly instead of dangling
        assert_eq!(orphan.recurrence_parent_id, None);
        assert_eq!(orphan.original_start_date, None);
    }
}
