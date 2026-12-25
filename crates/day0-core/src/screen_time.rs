//! ClipFlow 屏幕时间只读 SQLite WAL 直连引擎、Hindsight 分桶聚合器与简洁版并行泳道时间轴模型。
//!
//! 第一性原理设计：
//! - 零常驻网络/IPC 服务：按多候选优先级（覆盖目录 / 环境变量 / `runtime.json` / `data-location.json` / 插件父级与本地安装目录）
//!   校验 `sr_sessions` 表与最新时间戳，严格只读直连 ClipFlow `chenocr.db` WAL 快照（WAL 恢复异常自动以 `query_only=ON` 安全降级）；
//! - 完整复用 ClipFlow 简洁版时间轴的语义解析：自动补推历史 `domain IS NULL` 浏览器站点、友好站点名（哔哩哔哩 / GitHub / X / 斗鱼等）、
//!   窗口标题去噪清洗（去零宽字符 / 未读角标 / Edge 多标签计数 / 宿主后缀）、IDE 斜杠工作区、手动离线活动与离开空白；
//! - 同时输出「Hindsight 多日/对照分桶块」与「简洁版并行泳道主题与精确时刻块」，零帧级重复 SQL，所有排序 100% 确定性。

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};
use serde::Deserialize;

use crate::model::{AppLang, CalendarColor};
use crate::screen_time_sync::{
    SCREEN_TIME_SYNC_DETAIL_DAYS, SCREEN_TIME_SYNC_MAX_MOMENTS_PER_DAY, SCREEN_TIME_SYNC_SCHEMA,
    SCREEN_TIME_SYNC_SUMMARY_DAYS, SYNC_NONE_APP, ScreenTimeSyncSnapshot, SyncAppEntry, SyncBlock,
    SyncBlockApp, SyncCategoryEntry, SyncDayDetail, SyncDaySummary, SyncMoment, SyncThreadEntry,
};

pub const BUCKET_GRANULARITIES: [u16; 4] = [5, 15, 30, 60];
pub const MERGE_GAP_OPTIONS: [u16; 4] = [0, 2, 5, 15];
pub const DAY_COL_OPTIONS: [u8; 3] = [4, 6, 8];

/// ClipFlow 跨午夜单行会话最大保护跨度为 26h，这里取 48h 安全窗口以双端命中 `idx_sr_sessions_time` 索引。
const SESSION_LOOKBACK_MS: i64 = 48 * 3_600_000;
/// 对齐 ClipFlow `simple_mode.rs::EPHEMERAL_GLANCE_MS`（5 秒），不误杀稀疏历史日。
const EPHEMERAL_GLANCE_MS: i64 = 5_000;
/// 简洁版时间轴默认折叠阈值：>= 25 分钟无活动视为一次可折叠离开空白。
pub const FOLD_AWAY_MIN_MS: i64 = 25 * 60_000;

const BROWSER_EXES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "arc.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "zen.exe",
    "floorp.exe",
    "waterfox.exe",
    "tabbit browser.exe",
    "tabbit.exe",
    "safari",
];

const SLASH_WORKSPACE_EXES: &[&str] = &[
    "t3 code (beta).exe",
    "t3 code.exe",
    "t3code.exe",
];

const KNOWN_TLDS: &[&str] = &[
    ".com", ".cn", ".io", ".dev", ".app", ".org", ".net", ".rs", ".ai", ".so", ".tv", ".me", ".co",
];

/// Screencap / ClipFlow 简洁版 10 组协调身份色（浅色/深色各自优化饱和度与明度）。
pub const THREAD_PALETTE_LIGHT: [u32; 10] = [
    0x2563EB, // 钴蓝（IDE / 工作流）
    0xC2521A, // 焦糖橙（视频 / 社区）
    0xB8390E, // 砖红（核心工具）
    0x8B2FC9, // 绛紫（沟通）
    0x168A6E, // 翠绿（文档 / 创作）
    0x0E7490, // 湖青（浏览 / 检索）
    0xC0267D, // 莓红（影音 / 音乐）
    0xB45309, // 琥珀（资料 / 笔记）
    0x4F46E5, // 靛蓝（AI / 研发）
    0x475569, // 石板灰（系统 / 文件）
];

pub const THREAD_PALETTE_DARK: [u32; 10] = [
    0x3B82F6,
    0xD96B27,
    0xD94E28,
    0xA855F7,
    0x10B981,
    0x06B6D4,
    0xEC4899,
    0xF59E0B,
    0x6366F1,
    0x64748B,
];

// ───────────────────────── 数据模型 ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainUsage {
    pub domain: String,
    pub friendly_name: String,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUsage {
    pub app_id: i64,
    pub exe_key: String,
    pub display_name: String,
    pub icon_path: Option<Arc<Path>>,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
    pub duration_ms: i64,
    pub is_browser: bool,
    pub domains: Vec<DomainUsage>,
    pub primary_title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryShare {
    pub category_id: String,
    pub name: String,
    pub color_hex: u32,
    pub duration_ms: i64,
}

/// 合并后的 Hindsight 时间块（用于「屏幕时间周视图」「网格对照双轨」与详情浮卡）。
#[derive(Clone, Debug)]
pub struct ScreenTimeBlock {
    pub date: NaiveDate,
    pub start_min: u16,
    pub end_min: u16,
    pub dominant_cat_id: String,
    pub dominant_cat_name: String,
    pub dominant_color: u32,
    pub active_ms: i64,
    pub categories: Vec<CategoryShare>,
    pub apps: Vec<AppUsage>,
    pub primary_title: Option<String>,
}

impl ScreenTimeBlock {
    /// 映射到最贴合的 Day0 6 色语义，方便「一键转为日程」落入规划日历。
    pub fn suggested_calendar_color(&self) -> CalendarColor {
        match self.dominant_cat_id.as_str() {
            "development" | "work" | "browsing" | "flow" | "browse" => CalendarColor::Sky,
            "office" | "communication" | "create" => CalendarColor::Mint,
            "design" | "ai" | "video_creation" => CalendarColor::Lavender,
            "entertainment" | "video" | "music" | "distract" => CalendarColor::Amber,
            "games" => CalendarColor::Coral,
            _ => CalendarColor::Slate,
        }
    }

    pub fn suggested_event_title(&self) -> String {
        if let Some(ref title) = self.primary_title
            && !title.trim().is_empty() {
                return format!("{} · {}", self.dominant_cat_name, truncate_chars(title, 32));
            }
        if let Some(top_app) = self.apps.first() {
            if top_app.is_browser
                && let Some(top_dom) = top_app.domains.first() {
                    return format!("{} · {}", self.dominant_cat_name, top_dom.friendly_name);
                }
            format!("{} · {}", self.dominant_cat_name, top_app.display_name)
        } else {
            self.dominant_cat_name.clone()
        }
    }
}

/// 简洁版并行泳道中的单条主题列（如 `Antigravity`、`哔哩哔哩`、`day0`、`QQ`、`Tabbit Browser`）。
#[derive(Clone, Debug)]
pub struct DayThreadSummary {
    pub key: String,
    pub name: String,
    pub color_index: usize,
    pub icon_path: Option<Arc<Path>>,
    pub domain: Option<String>,
    pub duration_ms: i64,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
}

/// 简洁版并行泳道中的精确活跃时刻段（不按 15m 桶量化，完整保留真实起止分钟与清洗后标题）。
#[derive(Clone, Debug)]
pub struct DayMoment {
    pub id: i64,
    pub date: NaiveDate,
    pub thread_key: String,
    pub thread_name: String,
    pub color_index: usize,
    pub start_min_f: f32,
    pub end_min_f: f32,
    pub duration_ms: i64,
    pub title: String,
    pub app_name: String,
    pub exe_key: String,
    pub icon_path: Option<Arc<Path>>,
    pub domain: Option<String>,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
    pub session_count: usize,
}

impl DayMoment {
    /// 将单条或合并后的泳道时刻转为 `ScreenTimeBlock`，复用同一套磨砂详情浮卡与「转为日程」闭环。
    pub fn to_inspector_block(&self) -> ScreenTimeBlock {
        let start_min = (self.start_min_f.floor() as u16).min(23 * 60 + 55);
        let end_min = (self.end_min_f.ceil() as u16)
            .max(start_min + 1)
            .min(24 * 60);
        let domains = self
            .domain
            .as_ref()
            .map(|d| {
                vec![DomainUsage {
                    domain: d.clone(),
                    friendly_name: friendly_site_name(d),
                    duration_ms: self.duration_ms,
                }]
            })
            .unwrap_or_default();
        ScreenTimeBlock {
            date: self.date,
            start_min,
            end_min,
            dominant_cat_id: self.category_id.clone(),
            dominant_cat_name: self.thread_name.clone(),
            dominant_color: self.category_color,
            active_ms: self.duration_ms,
            categories: vec![CategoryShare {
                category_id: self.category_id.clone(),
                name: self.category_name.clone(),
                color_hex: self.category_color,
                duration_ms: self.duration_ms,
            }],
            apps: vec![AppUsage {
                app_id: 0,
                exe_key: self.exe_key.clone(),
                display_name: self.app_name.clone(),
                icon_path: self.icon_path.clone(),
                category_id: self.category_id.clone(),
                category_name: self.category_name.clone(),
                category_color: self.category_color,
                duration_ms: self.duration_ms,
                is_browser: is_browser_exe(&self.exe_key),
                domains,
                primary_title: (!self.title.is_empty()).then(|| self.title.clone()),
            }],
            primary_title: (!self.title.is_empty()).then(|| self.title.clone()),
        }
    }
}

/// 同列按 `merge_gap_mins` 合并后的可视化块（供 `SimpleTimeline` 风格日视图直接绘制，零 SQL 重查）。
#[derive(Clone, Debug)]
pub struct MergedLaneBlock {
    pub thread_key: String,
    pub thread_name: String,
    pub color_index: usize,
    pub start_min_f: f32,
    pub end_min_f: f32,
    pub active_ms: i64,
    pub title: String,
    pub session_count: usize,
    pub is_rest: bool,
    pub representative: DayMoment,
}

/// 可折叠的离开/空闲空白段（用于日视图展示 `离开 12h 02m` 横带）。
#[derive(Clone, Debug, PartialEq)]
pub struct AwayGap {
    pub start_min_f: f32,
    pub end_min_f: f32,
    pub duration_ms: i64,
}

/// 单日完整聚合结果（同时服务于 Hindsight 周/对照分桶、简洁版并行泳道日视图、自动定位首条活跃时刻）。
#[derive(Clone, Debug)]
pub struct ScreenTimeDayData {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub categories: Vec<CategoryShare>,
    pub blocks: Vec<ScreenTimeBlock>,
    /// 按累计活跃时长降序排列的主题泳道列表（对齐 ClipFlow 简洁版时间轴）
    pub threads: Vec<DayThreadSummary>,
    /// 精确活跃时刻列表（按 `start_min_f` 升序）
    pub moments: Vec<DayMoment>,
    /// 显式/隐式离开空白段（>= 25 分钟无活跃，用于折叠长空白）
    pub away_gaps: Vec<AwayGap>,
    /// 当日最早活跃分钟（用于切换历史日期时自动滚到活跃时段）
    pub first_active_min: Option<u16>,
    /// 当日最晚活跃分钟
    pub last_active_min: Option<u16>,
}

impl ScreenTimeDayData {
    /// 1:1 对齐 ClipFlow `SimpleTimelineView.tsx`：将指定列列表内的时刻按 `merge_gap_mins` 合并成整洁色块。
    pub fn build_lane_blocks(
        &self,
        top_keys: &[String],
        include_rest: bool,
        merge_gap_mins: u16,
    ) -> Vec<Vec<MergedLaneBlock>> {
        let top_set: HashSet<&str> = top_keys.iter().map(String::as_str).collect();
        let col_count = top_keys.len() + usize::from(include_rest);
        let mut cols: Vec<Vec<MergedLaneBlock>> = (0..col_count).map(|_| Vec::new()).collect();
        let gap_f = merge_gap_mins as f32;

        for m in &self.moments {
            let (col_idx, is_rest) = match top_keys.iter().position(|k| k == &m.thread_key) {
                Some(idx) => (idx, false),
                None if include_rest && !top_set.contains(m.thread_key.as_str()) => {
                    (top_keys.len(), true)
                }
                _ => continue,
            };
            let list = &mut cols[col_idx];
            let can_merge = !is_rest
                && merge_gap_mins > 0
                && list.last().is_some_and(|last| {
                    let gap = m.start_min_f - last.end_min_f;
                    let crossed_away = self
                        .away_gaps
                        .iter()
                        .any(|g| g.end_min_f > last.end_min_f && g.start_min_f < m.start_min_f);
                    !crossed_away && (-0.25..=gap_f).contains(&gap)
                });
            if can_merge {
                let last = list.last_mut().unwrap();
                last.end_min_f = last.end_min_f.max(m.end_min_f);
                last.active_ms += m.duration_ms;
                last.session_count += m.session_count;
                if m.duration_ms > last.representative.duration_ms && !m.title.is_empty() {
                    last.title = m.title.clone();
                    last.representative = m.clone();
                }
            } else {
                list.push(MergedLaneBlock {
                    thread_key: m.thread_key.clone(),
                    thread_name: m.thread_name.clone(),
                    color_index: m.color_index,
                    start_min_f: m.start_min_f,
                    end_min_f: m.end_min_f,
                    active_ms: m.duration_ms,
                    title: m.title.clone(),
                    session_count: m.session_count,
                    is_rest,
                    representative: m.clone(),
                });
            }
        }
        cols
    }
}

/// 轻量单日分类汇总（服务于月视图 42 天与年视图 365 天高速查询，不构建细粒度分桶）。
#[derive(Clone, Debug)]
pub struct ScreenTimeDaySummary {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub categories: Vec<CategoryShare>,
}

impl ScreenTimeDaySummary {
    pub fn dominant_color(&self) -> Option<u32> {
        self.categories.first().map(|c| c.color_hex)
    }
}

// ───────────────────────── 简洁版同源标题清洗与站点补推 ─────────────────────────

fn fnv1a_u64(key: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn stable_thread_color_index(key: &str) -> usize {
    (fnv1a_u64(key) as usize) % THREAD_PALETTE_LIGHT.len()
}

pub fn thread_accent_hex(color_index: usize, dark: bool) -> u32 {
    if dark {
        THREAD_PALETTE_DARK[color_index % THREAD_PALETTE_DARK.len()]
    } else {
        THREAD_PALETTE_LIGHT[color_index % THREAD_PALETTE_LIGHT.len()]
    }
}

#[inline]
fn ascii_lowercase_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

#[inline]
fn trim_ascii_lowercase_cow(s: &str) -> Cow<'_, str> {
    let t = s.trim();
    if t.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(t.to_ascii_lowercase())
    } else {
        Cow::Borrowed(t)
    }
}

#[inline]
fn clean_host_cow(raw: &str) -> Cow<'_, str> {
    let s = raw.trim().trim_end_matches('.');
    let stripped = if s.len() >= 4 && s.as_bytes()[..4].eq_ignore_ascii_case(b"www.") {
        &s[4..]
    } else {
        s
    };
    if stripped.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(stripped.to_ascii_lowercase())
    } else {
        Cow::Borrowed(stripped)
    }
}

pub fn clean_host(raw: &str) -> String {
    clean_host_cow(raw).into_owned()
}

pub fn friendly_site_name(host: &str) -> String {
    let h = clean_host(host);
    match h.as_str() {
        "github.com" => "GitHub".into(),
        "gitlab.com" => "GitLab".into(),
        "news.ycombinator.com" => "Hacker News".into(),
        "wikipedia.org" | "en.wikipedia.org" | "zh.wikipedia.org" => "Wikipedia".into(),
        "bilibili.com" => "哔哩哔哩".into(),
        "douyu.com" => "斗鱼".into(),
        "huya.com" => "虎牙".into(),
        "youtube.com" => "YouTube".into(),
        "x.com" | "twitter.com" => "X".into(),
        "bsky.app" => "Bluesky".into(),
        "zhihu.com" => "知乎".into(),
        "xiaohongshu.com" => "小红书".into(),
        "weibo.com" => "微博".into(),
        "douyin.com" => "抖音".into(),
        "juejin.cn" => "掘金".into(),
        "douban.com" => "豆瓣".into(),
        "reddit.com" => "Reddit".into(),
        "notion.so" => "Notion".into(),
        "figma.com" => "Figma".into(),
        "linear.app" => "Linear".into(),
        "chat.openai.com" | "chatgpt.com" => "ChatGPT".into(),
        "claude.ai" => "Claude".into(),
        "gemini.google.com" => "Gemini".into(),
        "aistudio.google.com" => "Google AI Studio".into(),
        "chat.deepseek.com" => "DeepSeek".into(),
        "perplexity.ai" => "Perplexity".into(),
        "developer.apple.com" => "Apple Developer".into(),
        "developer.mozilla.org" => "MDN".into(),
        "learn.microsoft.com" => "Microsoft Learn".into(),
        "stackoverflow.com" => "Stack Overflow".into(),
        "docs.rs" => "docs.rs".into(),
        "v2ex.com" => "V2EX".into(),
        "twitch.tv" => "Twitch".into(),
        "netflix.com" => "Netflix".into(),
        "localhost" => "Localhost".into(),
        _ => h
            .split('.')
            .next()
            .filter(|s| !s.is_empty())
            .map(|s| {
                let mut ch = s.chars();
                match ch.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
                    None => h.clone(),
                }
            })
            .unwrap_or(h),
    }
}

pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn strip_leading_unread_badge(s: &str) -> &str {
    let trimmed = s.trim_start();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some(rest) = trimmed.strip_prefix(open)
            && let Some(end_idx) = rest.find(close) {
                let inside = &rest[..end_idx];
                if !inside.is_empty()
                    && inside.len() <= 4
                    && inside.chars().all(|c| c.is_ascii_digit() || c == '+')
                {
                    let after = rest[end_idx + close.len_utf8()..].trim_start();
                    if !after.is_empty() {
                        return after;
                    }
                }
            }
    }
    for bullet in ["● ", "• "] {
        if let Some(after) = trimmed.strip_prefix(bullet) {
            let after = after.trim_start();
            if !after.is_empty() {
                return after;
            }
        }
    }
    trimmed
}

fn strip_edge_tab_count_tail(s: &str) -> &str {
    let trimmed = s.trim_end();
    if let Some(without_suffix) = trimmed.strip_suffix("个页面")
        && let Some(pos) = without_suffix.rfind("和另外") {
            let mid = without_suffix[pos + "和另外".len()..].trim();
            if !mid.is_empty() && mid.chars().all(|c| c.is_ascii_digit()) {
                let head = without_suffix[..pos].trim_end();
                if !head.is_empty() {
                    return head;
                }
            }
        }
    if let Some(without_suffix) = trimmed.strip_suffix("ページ")
        && let Some(pos) = without_suffix.rfind("および他") {
            let mid = without_suffix[pos + "および他".len()..].trim();
            if !mid.is_empty() && mid.chars().all(|c| c.is_ascii_digit()) {
                let head = without_suffix[..pos].trim_end();
                if !head.is_empty() {
                    return head;
                }
            }
        }
    for tail_kw in [" more pages", " more page"] {
        if let Some(without_suffix) = trimmed.strip_suffix(tail_kw)
            && let Some(pos) = without_suffix.rfind(" and ") {
                let mid = without_suffix[pos + " and ".len()..].trim();
                if !mid.is_empty() && mid.chars().all(|c| c.is_ascii_digit()) {
                    let head = without_suffix[..pos].trim_end();
                    if !head.is_empty() {
                        return head;
                    }
                }
            }
    }
    trimmed
}

fn is_host_app_or_profile_suffix(tail: &str, app_name: &str, stripped_host_once: bool) -> bool {
    let t = tail.trim();
    if t.is_empty() {
        return false;
    }
    let app_trim = app_name.trim();
    if !app_trim.is_empty() && t.eq_ignore_ascii_case(app_trim) {
        return true;
    }
    for suffix in [" Browser", " Dev", " (Beta)", ".exe"] {
        if let Some(base) = app_trim.strip_suffix(suffix) {
            let base = base.trim();
            if base.chars().count() >= 3 && t.eq_ignore_ascii_case(base) {
                return true;
            }
        }
    }
    let lower = t.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "tabbit"
            | "tabbit browser"
            | "google chrome"
            | "chrome"
            | "microsoft edge"
            | "edge"
            | "mozilla firefox"
            | "firefox"
            | "brave"
            | "brave browser"
            | "arc"
            | "safari"
            | "opera"
            | "vivaldi"
            | "visual studio code"
            | "vs code"
            | "vscode"
            | "cursor"
            | "windsurf"
            | "antigravity"
            | "zed"
            | "intellij idea"
            | "pycharm"
            | "webstorm"
            | "clion"
            | "rustrover"
            | "goland"
            | "jetbrains rider"
            | "file explorer"
    ) || t == "文件资源管理器"
    {
        return true;
    }
    if stripped_host_once
        && (matches!(lower.as_str(), "personal" | "work" | "inprivate" | "incognito")
            || matches!(
                t,
                "个人" | "工作" | "配置 1" | "用户配置 1" | "個人" | "職場" | "ゲスト"
            ))
    {
        return true;
    }
    if let Some(prefix) = t
        .strip_suffix("...")
        .or_else(|| t.strip_suffix('…'))
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let p_lower = prefix.to_ascii_lowercase();
        let app_lower = app_trim.to_ascii_lowercase();
        if !app_lower.is_empty() && app_lower.starts_with(&p_lower) {
            return true;
        }
        if p_lower.len() >= 4 {
            const KNOWN_TRUNC_HOSTS: &[&str] = &[
                "antigravity",
                "visual studio code",
                "google chrome",
                "microsoft edge",
                "mozilla firefox",
                "tabbit browser",
                "cursor",
                "windsurf",
            ];
            if KNOWN_TRUNC_HOSTS.iter().any(|h| h.starts_with(&p_lower)) {
                return true;
            }
        }
    }
    false
}

/// 清洗窗口标题中的宿主后缀、零宽字符、Edge 多标签计数与未读角标（与 ClipFlow 简洁版 100% 同源）。
pub fn clean_window_title_text(raw: &str, app_name: &str) -> String {
    let mut normalized = String::with_capacity(raw.len());
    let mut last_space = true;
    for ch in raw.chars() {
        if matches!(ch, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}') {
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                normalized.push(' ');
                last_space = true;
            }
        } else {
            normalized.push(ch);
            last_space = false;
        }
    }
    let mut cur: &str = strip_leading_unread_badge(normalized.trim());
    let mut stripped_host = false;
    for _ in 0..3 {
        cur = strip_edge_tab_count_tail(cur);
        let mut best_split: Option<(usize, usize)> = None;
        for sep in [" - ", " — ", " – ", " | "] {
            if let Some(pos) = cur.rfind(sep)
                && best_split.is_none_or(|(bp, _)| pos > bp) {
                    best_split = Some((pos, sep.len()));
                }
        }
        let Some((pos, sep_len)) = best_split else {
            break;
        };
        let left = cur[..pos].trim_end();
        let right = cur[pos + sep_len..].trim();
        if !left.is_empty() && is_host_app_or_profile_suffix(right, app_name, stripped_host) {
            cur = strip_edge_tab_count_tail(left);
            stripped_host = true;
        } else {
            break;
        }
    }
    cur.trim().to_string()
}

fn is_transient_title(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "new tab" | "about:blank" | "blank page" | "loading" | "loading..." | "untitled"
    ) || matches!(
        t,
        "新标签页"
            | "新建标签页"
            | "空白页"
            | "加载中"
            | "加载中..."
            | "无标题"
            | "無題"
            | "新しいタブ"
    )
}

fn contains_keyword_boundary(haystack: &str, kw: &str) -> bool {
    if kw.is_empty() {
        return false;
    }
    let ascii_word = kw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !ascii_word {
        return haystack.contains(kw);
    }
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(pos) = haystack[from..].find(kw) {
        let abs = from + pos;
        let end = abs + kw.len();
        let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        from = abs + 1;
    }
    false
}

fn looks_like_github_repo_title(title: &str) -> bool {
    let t = title.trim();
    for sep in [": ", "：", " · "] {
        if let Some((head, _)) = t.split_once(sep) {
            let candidate = head.rsplit(' ').next().unwrap_or(head).trim();
            if let Some((owner, repo)) = candidate.split_once('/')
                && !owner.is_empty()
                    && !repo.is_empty()
                    && !repo.contains('/')
                    && owner.len() <= 39
                    && repo.len() <= 80
                    && owner
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && repo
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
                {
                    return true;
                }
        }
    }
    false
}

fn infer_domain_from_title(title: &str) -> Option<String> {
    let lower = ascii_lowercase_cow(title);
    for token in lower.split(|c: char| {
        c.is_whitespace() || matches!(c, '|' | '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'')
    }) {
        let t = token
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches(['/', ',', '.', ';', ':']);
        if t.starts_with("localhost") || t.starts_with("127.0.0.1") {
            return Some("localhost".into());
        }
        if let Some(host) = t.split('/').next() {
            let host = host.split(':').next().unwrap_or(host);
            if host.contains('.')
                && host.len() >= 4
                && host.len() <= 64
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
                && KNOWN_TLDS.iter().any(|tld| host.ends_with(tld))
            {
                return Some(clean_host(host));
            }
        }
    }

    const SITE_MAP: &[(&[&str], &str)] = &[
        (
            &["bilibili", "哔哩哔哩", "_bilibili", "_游戏热门视频"],
            "bilibili.com",
        ),
        (&["斗鱼"], "douyu.com"),
        (&["虎牙直播"], "huya.com"),
        (&["youtube", " - youtube"], "youtube.com"),
        (
            &[
                "github",
                "github.com",
                "pull request",
                "pull requests",
                "拉取请求 ·",
                "issues ·",
                "问题 ·",
            ],
            "github.com",
        ),
        (&["gitlab"], "gitlab.com"),
        (&["wikipedia", "维基百科"], "wikipedia.org"),
        (&["figma"], "figma.com"),
        (&["notion"], "notion.so"),
        (&["linear"], "linear.app"),
        (&["知乎", "zhihu"], "zhihu.com"),
        (&["微博", "weibo"], "weibo.com"),
        (&["抖音", "douyin"], "douyin.com"),
        (&["小红书", "xiaohongshu"], "xiaohongshu.com"),
        (&[" / x", "twitter"], "x.com"),
        (&["bsky.social", "bsky.app", "bluesky"], "bsky.app"),
        (&["reddit"], "reddit.com"),
        (&["stack overflow", "stackoverflow"], "stackoverflow.com"),
        (&["mdn web docs", "mdn"], "developer.mozilla.org"),
        (
            &["apple developer", "human interface guidelines"],
            "developer.apple.com",
        ),
        (&["docs.rs", "crates.io"], "docs.rs"),
        (
            &["google ai studio", "google ai 工作室", "aistudio.google.com"],
            "aistudio.google.com",
        ),
        (&["chatgpt"], "chatgpt.com"),
        (&["claude"], "claude.ai"),
        (&["gemini"], "gemini.google.com"),
        (&["deepseek"], "chat.deepseek.com"),
        (&["perplexity"], "perplexity.ai"),
        (&["掘金", "juejin"], "juejin.cn"),
        (&["v2ex"], "v2ex.com"),
        (&["豆瓣", "douban"], "douban.com"),
        (&["twitch"], "twitch.tv"),
        (&["netflix"], "netflix.com"),
    ];
    for (patterns, dom) in SITE_MAP {
        if patterns
            .iter()
            .any(|p| contains_keyword_boundary(lower.as_ref(), p))
        {
            return Some((*dom).to_string());
        }
    }
    if looks_like_github_repo_title(title) {
        return Some("github.com".to_string());
    }
    None
}

/// 零迁移自愈历史 `domain IS NULL` 的浏览器会话域名。
pub fn infer_browser_domain(
    exe_key: &str,
    app_name: &str,
    raw_title: &str,
    subwindow_name: &str,
) -> Option<String> {
    if !is_browser_exe(exe_key) {
        return None;
    }
    if !subwindow_name.is_empty() {
        let clean_sub = clean_window_title_text(subwindow_name, app_name);
        if !clean_sub.is_empty()
            && let Some(d) = infer_domain_from_title(&clean_sub) {
                return Some(d);
            }
    }
    if !raw_title.is_empty() {
        let clean_raw = clean_window_title_text(raw_title, app_name);
        if !clean_raw.is_empty() {
            return infer_domain_from_title(&clean_raw);
        }
    }
    None
}

fn extract_slash_workspace(exe_key: &str, title: &str) -> Option<String> {
    let key = exe_key.trim();
    if !SLASH_WORKSPACE_EXES
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
    {
        return None;
    }
    let (left, right) = title.split_once(" / ")?;
    if right.trim().is_empty() {
        return None;
    }
    let ws = left.trim().trim_start_matches(['●', '•', '*']).trim();
    if ws.chars().count() >= 2 && ws.len() <= 64 && !ws.contains(':') {
        Some(ws.to_string())
    } else {
        None
    }
}

fn strip_slash_workspace_prefix<'a>(title: &'a str, ws: &str) -> &'a str {
    let trimmed = title.trim();
    if let Some((left, right)) = trimmed.split_once(" / ") {
        let l = left.trim().trim_start_matches(['●', '•', '*']).trim();
        let r = right.trim();
        if !r.is_empty() && l.eq_ignore_ascii_case(ws.trim()) {
            return r;
        }
    }
    trimmed
}

// ───────────────────────── categories.json 解析与分类引擎 ─────────────────────────

#[derive(Clone, Debug, Deserialize)]
struct RawCategoryDef {
    id: String,
    name: String,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct RawCategoryRule {
    #[serde(default)]
    exe: Option<String>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    title_contains: Option<String>,
    category_id: String,
}

#[derive(Clone, Debug, Deserialize)]
struct RawCategoriesFile {
    #[serde(default)]
    categories: Vec<RawCategoryDef>,
    #[serde(default)]
    rules: Vec<RawCategoryRule>,
}

#[derive(Clone, Debug)]
pub struct CategoryMeta {
    pub id: String,
    pub name: String,
    pub color_hex: u32,
}

#[derive(Clone, Debug)]
struct CompiledRule {
    exe_lower: Option<String>,
    domain_lower: Option<String>,
    title_lower: Option<String>,
    category_id: String,
}

#[derive(Clone, Debug)]
struct CompiledDomainRule {
    exe_lower: Option<String>,
    title_lower: Option<String>,
    cat_idx: usize,
    is_video: bool,
}

#[derive(Clone, Debug)]
struct CompiledTitleRule {
    exe_lower: Option<String>,
    title_lower: String,
    cat_idx: usize,
}

#[derive(Clone, Copy, Debug)]
struct CompiledExeRule {
    cat_idx: usize,
    is_browsing: bool,
}

#[derive(Clone, Debug)]
pub struct CategoryClassifier {
    cat_list: Vec<CategoryMeta>,
    cat_index: HashMap<String, usize>,
    domain_rules: Vec<CompiledDomainRule>,
    domain_index: HashMap<String, Vec<usize>>,
    title_rules: Vec<CompiledTitleRule>,
    exe_exact: HashMap<String, (CompiledExeRule, Option<usize>)>,
    exe_contains: Vec<(&'static str, usize)>,
    cat_work: Option<usize>,
    cat_dev: usize,
    cat_browsing: usize,
    cat_entertainment: usize,
    cat_video: Option<usize>,
    cat_ai: Option<usize>,
    cat_design: Option<usize>,
    cat_office: Option<usize>,
    cat_utilities: usize,
}

impl CategoryClassifier {
    pub fn load_from_dir(data_dir: &Path, lang: AppLang) -> Self {
        let path = data_dir.join("categories.json");
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<RawCategoriesFile>(&raw)
                && !parsed.categories.is_empty() {
                    return Self::from_parsed(parsed, lang);
                }
        Self::builtin_default(lang)
    }

    fn build_indexed(
        mut cats: HashMap<String, CategoryMeta>,
        rules: Vec<CompiledRule>,
        lang: AppLang,
    ) -> Self {
        for (id, zh, ja, col) in [
            ("development", "开发编程", "開発", 0x4C7DF0),
            ("work", "工作", "仕事", 0x14B8A6),
            ("browsing", "网页浏览", "ブラウジング", 0x3B82F6),
            ("entertainment", "娱乐休闲", "娯楽", 0xF59E0B),
            ("video", "影音视频", "動画", 0xEA8C38),
            ("utilities", "效率与系统", "ユーティリティ", 0x8B93A3),
        ] {
            cats.entry(id.to_string()).or_insert_with(|| CategoryMeta {
                id: id.to_string(),
                name: match lang {
                    AppLang::Zh => zh.to_string(),
                    AppLang::Ja => ja.to_string(),
                },
                color_hex: col,
            });
        }

        let mut cat_list = Vec::with_capacity(cats.len());
        let mut cat_index = HashMap::with_capacity(cats.len());
        for (id, meta) in cats {
            let idx = cat_list.len();
            cat_list.push(meta);
            cat_index.insert(id, idx);
        }

        let mut domain_rules = Vec::new();
        let mut domain_index: HashMap<String, Vec<usize>> = HashMap::new();
        let mut title_rules = Vec::new();
        let mut exe_exact: HashMap<String, (CompiledExeRule, Option<usize>)> = HashMap::new();

        for r in rules {
            let Some(&cat_idx) = cat_index.get(&r.category_id) else {
                continue;
            };
            if let Some(dom) = r.domain_lower {
                let d_idx = domain_rules.len();
                let is_video = r.category_id == "video";
                domain_rules.push(CompiledDomainRule {
                    exe_lower: r.exe_lower,
                    title_lower: r.title_lower,
                    cat_idx,
                    is_video,
                });
                domain_index.entry(dom).or_default().push(d_idx);
            } else if let Some(title) = r.title_lower {
                title_rules.push(CompiledTitleRule {
                    exe_lower: r.exe_lower,
                    title_lower: title,
                    cat_idx,
                });
            } else if let Some(exe) = r.exe_lower {
                let is_browsing = r.category_id == "browsing";
                match exe_exact.get_mut(&exe) {
                    None => {
                        exe_exact.insert(
                            exe,
                            (
                                CompiledExeRule {
                                    cat_idx,
                                    is_browsing,
                                },
                                None,
                            ),
                        );
                    }
                    Some((first, non_browsing_override)) => {
                        if first.is_browsing && !is_browsing && non_browsing_override.is_none() {
                            *non_browsing_override = Some(cat_idx);
                        }
                    }
                }
            }
        }

        let mut exe_contains: Vec<(&'static str, usize)> = Vec::with_capacity(6);
        if let Some(&dev_i) = cat_index.get("development") {
            exe_contains.push(("t3 code", dev_i));
            exe_contains.push(("antigravity", dev_i));
            exe_contains.push(("day0", dev_i));
        }
        if let Some(&comm_i) = cat_index.get("communication") {
            exe_contains.push(("qqkit", comm_i));
        }
        if let Some(&files_i) = cat_index.get("files") {
            exe_contains.push(("pulse", files_i));
        }
        if let Some(&clip_i) = cat_index.get("system").or_else(|| cat_index.get("utilities")) {
            exe_contains.push(("clipflow", clip_i));
        }

        let cat_work = cat_index.get("work").copied();
        let cat_dev = cat_index["development"];
        let cat_browsing = cat_index["browsing"];
        let cat_entertainment = cat_index["entertainment"];
        let cat_video = cat_index.get("video").copied();
        let cat_ai = cat_index.get("ai").copied();
        let cat_design = cat_index.get("design").copied();
        let cat_office = cat_index.get("office").copied();
        let cat_utilities = cat_index["utilities"];

        Self {
            cat_list,
            cat_index,
            domain_rules,
            domain_index,
            title_rules,
            exe_exact,
            exe_contains,
            cat_work,
            cat_dev,
            cat_browsing,
            cat_entertainment,
            cat_video,
            cat_ai,
            cat_design,
            cat_office,
            cat_utilities,
        }
    }

    #[inline]
    fn cat_by_id(&self, id: &str) -> Option<&CategoryMeta> {
        self.cat_index.get(id).map(|&idx| &self.cat_list[idx])
    }

    fn from_parsed(file: RawCategoriesFile, lang: AppLang) -> Self {
        let mut cats = HashMap::with_capacity(file.categories.len() + 6);
        let parent_colors: HashMap<String, u32> = file
            .categories
            .iter()
            .filter_map(|c| {
                c.color
                    .as_deref()
                    .and_then(parse_hex_color)
                    .map(|col| (c.id.clone(), col))
            })
            .collect();

        for def in file.categories {
            let color_hex = def
                .color
                .as_deref()
                .and_then(parse_hex_color)
                .or_else(|| {
                    def.parent_id
                        .as_deref()
                        .and_then(|p| parent_colors.get(p).copied())
                })
                .unwrap_or_else(|| fallback_color_for_id(&def.id));
            let name = localized_category_name(&def.id, &def.name, lang);
            cats.insert(
                def.id.clone(),
                CategoryMeta {
                    id: def.id,
                    name,
                    color_hex,
                },
            );
        }

        let rules: Vec<CompiledRule> = file
            .rules
            .into_iter()
            .filter(|r| cats.contains_key(&r.category_id))
            .map(|r| {
                let dom = r
                    .domain
                    .map(|s| clean_host(&s))
                    .filter(|s| !s.is_empty());
                CompiledRule {
                    exe_lower: r
                        .exe
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty()),
                    domain_lower: dom,
                    title_lower: r
                        .title_contains
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty()),
                    category_id: r.category_id,
                }
            })
            .collect();

        Self::build_indexed(cats, rules, lang)
    }

    /// 完整内置 ClipFlow 默认规则集（新装 ClipFlow 无 legacy `categories.json` 时同样 100% 精准归类）。
    pub fn builtin_default(lang: AppLang) -> Self {
        let mut cats = HashMap::new();
        for (id, zh, ja, color) in [
            ("development", "开发编程", "開発", 0x4C7DF0),
            ("ai", "AI 助手", "AI", 0x9478E6),
            ("design", "设计与创作", "デザイン", 0xA678D6),
            ("office", "办公与笔记", "オフィス", 0x10B981),
            ("communication", "沟通协作", "連絡", 0x6366F1),
            ("video_creation", "剪辑与录屏", "動画制作", 0xC4759B),
            ("work", "工作", "仕事", 0x14B8A6),
            ("browsing", "网页浏览", "ブラウジング", 0x3B82F6),
            ("entertainment", "娱乐休闲", "娯楽", 0xF59E0B),
            ("video", "影音视频", "動画", 0xEA8C38),
            ("music", "音乐音频", "音楽", 0xEC4899),
            ("games", "游戏", "ゲーム", 0xEF4444),
            ("files", "文件与传输", "ファイル", 0x7895A8),
            ("system", "系统工具", "システム", 0x8D929E),
            ("utilities", "效率与系统", "ユーティリティ", 0x8B93A3),
        ] {
            cats.insert(
                id.to_string(),
                CategoryMeta {
                    id: id.to_string(),
                    name: match lang {
                        AppLang::Zh => zh.to_string(),
                        AppLang::Ja => ja.to_string(),
                    },
                    color_hex: color,
                },
            );
        }

        let mut rules = Vec::new();
        let mut add_exe = |exe: &str, cid: &str| {
            rules.push(CompiledRule {
                exe_lower: Some(exe.to_ascii_lowercase()),
                domain_lower: None,
                title_lower: None,
                category_id: cid.to_string(),
            });
        };

        for exe in [
            "code.exe", "cursor.exe", "windsurf.exe", "antigravity.exe", "zed.exe",
            "t3 code (beta).exe", "t3 code.exe", "t3code.exe", "trae.exe", "kiro.exe",
            "devenv.exe", "rider64.exe", "rustrover64.exe", "idea64.exe", "pycharm64.exe",
            "webstorm64.exe", "goland64.exe", "clion64.exe", "windowsterminal.exe",
            "powershell.exe", "pwsh.exe", "cmd.exe", "wezterm-gui.exe", "githubdesktop.exe",
            "fork.exe", "postman.exe", "docker desktop.exe", "day0.exe",
        ] {
            add_exe(exe, "development");
        }
        for exe in [
            "figma.exe", "photoshop.exe", "illustrator.exe", "blender.exe",
            "affinitydesigner.exe", "affinityphoto.exe", "krita.exe",
        ] {
            add_exe(exe, "design");
        }
        for exe in [
            "winword.exe", "excel.exe", "powerpnt.exe", "wps.exe",
            "obsidian.exe", "notion.exe", "typora.exe", "logseq.exe", "acrobat.exe",
        ] {
            add_exe(exe, "office");
        }
        for exe in [
            "feishu.exe", "lark.exe", "dingtalk.exe", "wechat.exe", "weixin.exe",
            "qq.exe", "qqkit.exe", "tim.exe", "slack.exe", "discord.exe",
            "teams.exe", "ms-teams.exe", "zoom.exe", "telegram.exe",
        ] {
            add_exe(exe, "communication");
        }
        for exe in ["chatgpt.exe", "claude.exe", "lm studio.exe"] {
            add_exe(exe, "ai");
        }
        for exe in [
            "jianyingpro.exe", "capcut.exe", "adobe premiere pro.exe",
            "afterfx.exe", "resolve.exe", "obs64.exe",
        ] {
            add_exe(exe, "video_creation");
        }
        for exe in [
            "chrome.exe", "msedge.exe", "firefox.exe", "brave.exe",
            "arc.exe", "zen.exe", "tabbit.exe", "tabbit browser.exe",
        ] {
            add_exe(exe, "browsing");
        }
        for exe in [
            "spotify.exe", "cloudmusic.exe", "qqmusic.exe", "foobar2000.exe", "musicbee.exe",
        ] {
            add_exe(exe, "music");
        }
        for exe in ["vlc.exe", "potplayermini64.exe", "potplayermini.exe"] {
            add_exe(exe, "video");
        }
        for exe in [
            "steam.exe", "steamwebhelper.exe", "epicgameslauncher.exe", "battle.net.exe",
        ] {
            add_exe(exe, "games");
        }
        for exe in [
            "explorer.exe", "everything.exe", "files.exe", "pulse.exe",
            "7zfm.exe", "qbittorrent.exe", "baidunetdisk.exe",
        ] {
            add_exe(exe, "files");
        }
        for exe in ["taskmgr.exe", "chenocr.exe", "clipflow dev.exe", "clipflow.exe"] {
            add_exe(exe, "system");
        }

        let mut add_dom = |dom: &str, cid: &str| {
            let d = clean_host(dom);
            rules.push(CompiledRule {
                exe_lower: None,
                domain_lower: Some(d),
                title_lower: None,
                category_id: cid.to_string(),
            });
        };
        for (dom, cid) in [
            ("github.com", "development"),
            ("gitlab.com", "development"),
            ("docs.rs", "development"),
            ("stackoverflow.com", "development"),
            ("developer.mozilla.org", "development"),
            ("developer.apple.com", "development"),
            ("localhost", "development"),
            ("chatgpt.com", "ai"),
            ("claude.ai", "ai"),
            ("gemini.google.com", "ai"),
            ("aistudio.google.com", "ai"),
            ("chat.deepseek.com", "ai"),
            ("perplexity.ai", "ai"),
            ("figma.com", "design"),
            ("notion.so", "office"),
            ("linear.app", "work"),
            ("bilibili.com", "video"),
            ("youtube.com", "video"),
            ("douyu.com", "video"),
            ("huya.com", "video"),
            ("twitch.tv", "video"),
            ("netflix.com", "video"),
            ("douyin.com", "video"),
            ("x.com", "entertainment"),
            ("twitter.com", "entertainment"),
            ("weibo.com", "entertainment"),
            ("xiaohongshu.com", "entertainment"),
            ("reddit.com", "entertainment"),
            ("zhihu.com", "browsing"),
        ] {
            add_dom(dom, cid);
        }

        Self::build_indexed(cats, rules, lang)
    }

    /// 精确对齐 ClipFlow 分类优先级：域名规则 > 标题规则 > 进程 exe 规则（泛化浏览器规则不覆盖明确 stage）> stage 回退。
    pub fn classify(
        &self,
        exe_key: &str,
        domain: Option<&str>,
        raw_title: &str,
        stage: &str,
    ) -> &CategoryMeta {
        let exe_l = trim_ascii_lowercase_cow(exe_key);
        let dom_l = domain.map(clean_host_cow).filter(|d| !d.is_empty());
        let mut title_l: Option<Cow<'_, str>> = None;

        // 1. 优先命中域名规则（按域名与父级后缀 O(点数) 哈希索引，同时严格保留原始规则先后顺序）
        if let Some(ref d) = dom_l {
            if !self.domain_index.is_empty() {
                let mut best_rule_idx: Option<usize> = None;
                let mut cur: &str = d.as_ref();
                loop {
                    if let Some(indices) = self.domain_index.get(cur) {
                        for &r_idx in indices {
                            if best_rule_idx.is_some_and(|b| r_idx >= b) {
                                break;
                            }
                            let r = &self.domain_rules[r_idx];
                            let exe_ok = r
                                .exe_lower
                                .as_deref()
                                .is_none_or(|re| re == exe_l.as_ref());
                            if !exe_ok {
                                continue;
                            }
                            let title_ok = match r.title_lower.as_deref() {
                                None => true,
                                Some(rt) => {
                                    let tl = title_l
                                        .get_or_insert_with(|| ascii_lowercase_cow(raw_title));
                                    tl.contains(rt)
                                }
                            };
                            if title_ok {
                                best_rule_idx = Some(r_idx);
                                break;
                            }
                        }
                    }
                    match cur.find('.') {
                        Some(dot) => cur = &cur[dot + 1..],
                        None => break,
                    }
                }
                if let Some(r_idx) = best_rule_idx {
                    let r = &self.domain_rules[r_idx];
                    // 尊重 ClipFlow 的视频学习判定：若 B 站 / YouTube 被标为 create/flow 则归入工作学习而非纯娱乐
                    if r.is_video && matches!(stage, "flow" | "create")
                        && let Some(w_idx) = self.cat_work {
                            return &self.cat_list[w_idx];
                        }
                    return &self.cat_list[r.cat_idx];
                }
            }
            // 内置常见娱乐/AI/开发域名兜底（防止旧版精简 categories.json 遗漏 x.com/douyu.com 等规则导致被浏览器泛化规则吞掉）
            let builtin_idx = match d.as_ref() {
                "x.com" | "twitter.com" | "weibo.com" | "xiaohongshu.com" | "reddit.com" => {
                    Some(self.cat_entertainment)
                }
                "douyu.com" | "huya.com" | "douyin.com" | "twitch.tv" | "netflix.com" => {
                    self.cat_video
                }
                "aistudio.google.com" | "chat.deepseek.com" | "perplexity.ai" => self.cat_ai,
                "docs.rs" | "stackoverflow.com" | "developer.mozilla.org"
                | "developer.apple.com" | "gitlab.com" | "localhost" => Some(self.cat_dev),
                "figma.com" => self.cat_design,
                "notion.so" => self.cat_office,
                _ => None,
            };
            if let Some(idx) = builtin_idx {
                return &self.cat_list[idx];
            }
        }

        // 2. 命中标题包含规则
        if !self.title_rules.is_empty() && !raw_title.is_empty() {
            let tl = title_l.get_or_insert_with(|| ascii_lowercase_cow(raw_title));
            for r in &self.title_rules {
                let exe_ok = r
                    .exe_lower
                    .as_deref()
                    .is_none_or(|re| re == exe_l.as_ref());
                if exe_ok && tl.contains(r.title_lower.as_str()) {
                    return &self.cat_list[r.cat_idx];
                }
            }
        }

        // 3. 命中进程 exe 规则（O(1) 哈希查表；泛化浏览器 browsing 规则不遮蔽明确的 flow/create/distract stage）
        let mut generic_browser_hit: Option<&CategoryMeta> = None;
        if !exe_l.is_empty() {
            if let Some(&(first, non_browsing_override)) = self.exe_exact.get(exe_l.as_ref()) {
                if first.is_browsing && matches!(stage, "flow" | "create" | "distract") {
                    if let Some(ov_idx) = non_browsing_override {
                        return &self.cat_list[ov_idx];
                    }
                    generic_browser_hit = Some(&self.cat_list[first.cat_idx]);
                } else {
                    return &self.cat_list[first.cat_idx];
                }
            }

            // 4. 常见工具兜底（覆盖 T3 Code / Antigravity / Day0 / QQKit / Pulse / ClipFlow）
            for &(needle, cat_idx) in &self.exe_contains {
                if exe_l.contains(needle) {
                    return &self.cat_list[cat_idx];
                }
            }
        }

        // 5. stage 精细兜底
        match stage {
            "flow" => &self.cat_list[self.cat_dev],
            "create" => self
                .cat_work
                .map(|i| &self.cat_list[i])
                .unwrap_or(&self.cat_list[self.cat_utilities]),
            "distract" => &self.cat_list[self.cat_entertainment],
            _ if generic_browser_hit.is_some() || is_browser_exe(exe_l.as_ref()) => {
                &self.cat_list[self.cat_browsing]
            }
            _ => &self.cat_list[self.cat_utilities],
        }
    }
}

fn localized_category_name(id: &str, raw_name: &str, lang: AppLang) -> String {
    if lang == AppLang::Zh {
        return raw_name.to_string();
    }
    match id {
        "work" | "create" => "仕事",
        "development" | "flow" => "開発",
        "design" => "デザイン",
        "office" => "オフィス",
        "communication" => "連絡",
        "ai" => "AI",
        "video_creation" => "動画制作",
        "browsing" | "browse" => "ブラウジング",
        "entertainment" | "distract" => "娯楽",
        "music" => "音楽",
        "video" => "動画",
        "games" => "ゲーム",
        "utilities" => "ツール",
        "files" => "ファイル",
        "system" => "システム",
        _ => raw_name,
    }
    .to_string()
}

fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

fn fallback_color_for_id(id: &str) -> u32 {
    match id {
        "development" | "flow" => 0x4C7DF0,
        "work" | "create" => 0x14B8A6,
        "design" => 0xA678D6,
        "office" => 0x10B981,
        "communication" => 0x6366F1,
        "ai" => 0x9478E6,
        "browsing" | "browse" => 0x3B82F6,
        "entertainment" | "video" | "distract" => 0xEA8C38,
        "music" => 0xEC4899,
        "games" => 0xEF4444,
        _ => 0x8B93A3,
    }
}

pub fn is_browser_exe(exe_key: &str) -> bool {
    let key = exe_key.trim();
    BROWSER_EXES.iter().any(|b| b.eq_ignore_ascii_case(key))
}

// ───────────────────────── ClipFlow 多候选探测与安全 WAL 打开 ─────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClipFlowRuntimePointer {
    data_dir: Option<String>,
    db_path: Option<String>,
}

#[derive(Deserialize)]
struct ClipFlowDataLocation {
    root: Option<String>,
}

/// 轻量校验候选目录的 `chenocr.db` 是否存在 `sr_sessions` 并返回 `(has_sr, max_end_ms, mtime)` 用于多库排序。
fn probe_candidate_db(dir: &Path) -> (bool, i64, SystemTime) {
    let db = dir.join("chenocr.db");
    let m_db = std::fs::metadata(&db)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let m_wal = std::fs::metadata(dir.join("chenocr.db-wal"))
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mtime = m_db.max(m_wal);

    let Ok(conn) = open_sqlite_readonly_safe(&db) else {
        return (false, 0, mtime);
    };
    let has_sr: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='sr_sessions')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v != 0)
        .unwrap_or(false);
    if !has_sr {
        return (false, 0, mtime);
    }
    let max_end: i64 = conn
        .query_row(
            "SELECT end_ms FROM sr_sessions
             WHERE (stage IS NULL OR stage != 'away')
               AND (source IS NULL OR source != 'away')
             ORDER BY start_ms DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0);
    (true, max_end, mtime)
}

/// 按第一性原理多候选探测本机 ClipFlow 数据目录（支持自定义覆盖、环境变量、`runtime.json`、`data-location.json`、便携与安装版）。
/// 返回按优先级与活跃度排好序的候选列表，永不因首个旧库缺少 `sr_sessions` 而中断回退。
pub fn discover_clipflow_candidates(override_dir: Option<&str>) -> Vec<PathBuf> {
    let has_db = |dir: &Path| dir.join("chenocr.db").is_file();
    let mut priority: Vec<PathBuf> = Vec::new();
    let mut push_priority = |p: PathBuf| {
        if has_db(&p) && !priority.iter().any(|c| c == &p) {
            priority.push(p);
        }
    };

    // 1. 用户手动指定的目录
    if let Some(raw) = override_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if has_db(&p) {
            push_priority(p);
        } else if p.file_name().is_some_and(|n| n == "chenocr.db") && p.is_file()
            && let Some(parent) = p.parent() {
                push_priority(parent.to_path_buf());
            }
    }

    // 2. ClipFlow 插件启动器注入的环境变量
    if let Some(dir) = std::env::var_os("CLIPFLOW_DATA_DIR").filter(|s| !s.is_empty()) {
        push_priority(PathBuf::from(dir));
    }
    if let Some(db) = std::env::var_os("CLIPFLOW_DB_PATH").filter(|s| !s.is_empty()) {
        let p = PathBuf::from(db);
        if p.is_file()
            && let Some(parent) = p.parent() {
                push_priority(parent.to_path_buf());
            }
    }

    // 3. ClipFlow 启动时发布的 `%LOCALAPPDATA%\ClipFlow\runtime.json`（优先）或 `%APPDATA%\ClipFlow\runtime.json`
    for env_key in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let rt_file = PathBuf::from(base).join("ClipFlow").join("runtime.json");
            if let Ok(raw) = std::fs::read_to_string(&rt_file)
                && let Ok(ptr) = serde_json::from_str::<ClipFlowRuntimePointer>(&raw) {
                    if let Some(dir) = ptr.data_dir.map(PathBuf::from) {
                        push_priority(dir);
                    }
                    if let Some(db) = ptr.db_path.map(PathBuf::from)
                        && db.is_file()
                            && let Some(parent) = db.parent() {
                                push_priority(parent.to_path_buf());
                            }
                }
        }
    }

    // 4. 回退候选池：同时探测插件父级、便携 `data/`、开发相邻 `dev-app/data`、以及 `%APPDATA%` 各品牌目录与 `data-location.json`
    let mut fallback: Vec<PathBuf> = Vec::new();
    let mut push_fb = |p: PathBuf| {
        if has_db(&p)
            && !priority.iter().any(|c| c == &p)
            && !fallback.iter().any(|c| c == &p)
        {
            fallback.push(p);
        }
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent() {
            let mut cur = exe_dir;
            for _ in 0..6 {
                push_fb(cur.to_path_buf());
                push_fb(cur.join("data"));
                push_fb(cur.join("dev-app").join("data"));
                match cur.parent() {
                    Some(p) => cur = p,
                    None => break,
                }
            }
        }

    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = cwd.as_path();
        for _ in 0..5 {
            push_fb(cur.join("data"));
            push_fb(cur.join("dev-app").join("data"));
            match cur.parent() {
                Some(p) => cur = p,
                None => break,
            }
        }
    }

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let appdata = PathBuf::from(appdata);
        for name in ["ClipFlow", "DATO OCR", "DATO COR", "CHENOCR"] {
            let dir = appdata.join(name);
            // 解析 ClipFlow 设置里迁出数据目录的 `data-location.json`
            if let Ok(raw) = std::fs::read_to_string(dir.join("data-location.json"))
                && let Ok(loc) = serde_json::from_str::<ClipFlowDataLocation>(&raw)
                    && let Some(root) = loc.root.map(PathBuf::from) {
                        push_fb(root);
                    }
            push_fb(dir);
        }
    }

    // 回退池按「含 sr_sessions > 最新会话 end_ms > 文件/WAL 修改时间」降序排序，杜绝命中陈旧无表库
    let mut scored: Vec<(PathBuf, bool, i64, SystemTime)> = fallback
        .into_iter()
        .map(|d| {
            let (has_sr, max_end, mtime) = probe_candidate_db(&d);
            (d, has_sr, max_end, mtime)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.3.cmp(&a.3))
    });
    priority.extend(scored.into_iter().map(|(d, _, _, _)| d));
    priority
}

pub fn discover_clipflow_data_dir(override_dir: Option<&str>) -> Option<PathBuf> {
    discover_clipflow_candidates(override_dir).into_iter().next()
}

/// 严格只读打开 SQLite WAL 数据库：
/// - 首选 `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX` + `PRAGMA query_only = ON` + `busy_timeout = 5000`；
/// - 若 Windows 上存在未检查点 `-wal` 且无活跃写进程触发 `SQLITE_READONLY_RECOVERY / CANTINIT`，
///   安全回退为 `SQLITE_OPEN_READ_WRITE` 并立即 `PRAGMA query_only = ON`（仅允许 SQLite 建立 `-shm` 索引，严禁任何写操作）。
fn open_sqlite_readonly_safe(db_file: &Path) -> Result<Connection, String> {
    let ro_flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match Connection::open_with_flags(db_file, ro_flags) {
        Ok(c) => {
            let _ = c.execute_batch(
                "PRAGMA query_only = ON;
                 PRAGMA busy_timeout = 5000;
                 PRAGMA cache_size = -512;
                 PRAGMA temp_store = MEMORY;",
            );
            // 探测一次读查询，确认不会因 WAL 恢复或缺少 -shm 报 SQLITE_READONLY
            match c.query_row("SELECT 1 FROM sqlite_master LIMIT 1", [], |r| r.get::<_, i64>(0)) {
                Ok(_) => return Ok(c),
                Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(c),
                Err(rusqlite::Error::SqliteFailure(err, _))
                    if err.code == ErrorCode::ReadOnly || err.code == ErrorCode::CannotOpen =>
                {
                    drop(c);
                    let rw_flags =
                        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                    Connection::open_with_flags(db_file, rw_flags)
                        .map_err(|e| format!("打开 ClipFlow WAL 数据库失败：{e}"))?
                }
                Err(e) => return Err(format!("读取 ClipFlow 数据库失败：{e}")),
            }
        }
        Err(e) => return Err(format!("只读打开 ClipFlow 数据库失败：{e}")),
    };
    conn.execute_batch(
        "PRAGMA query_only = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -512;
         PRAGMA temp_store = MEMORY;",
    )
    .map_err(|e| format!("配置只读模式失败：{e}"))?;
    Ok(conn)
}

// ───────────────────────── 只读 SQLite WAL 连接与聚合引擎 ─────────────────────────

struct RawSessionRow {
    id: i64,
    start_ms: i64,
    end_ms: i64,
    app_id: i64,
    title_id: Option<i64>,
    exe_key: String,
    display_name: String,
    icon_rel_path: Option<String>,
    raw_title: String,
    subwindow_name: String,
    domain: Option<String>,
    git_repo: Option<String>,
    stage: String,
    source: String,
    manual_note: Option<String>,
}

struct ResolvedTitleInfo {
    display_name: String,
    app_key: String,
    eff_domain: Option<String>,
    clean_title: String,
    title_distinct: bool,
    thread_key: String,
    thread_name: String,
    color_index: usize,
}

pub struct ClipFlowScreenTimeReader {
    data_dir: PathBuf,
    conn: Connection,
    classifier: CategoryClassifier,
    categories_mtime: Option<SystemTime>,
    lang: AppLang,
    icon_cache: HashMap<String, Option<Arc<Path>>>,
}

impl ClipFlowScreenTimeReader {
    /// 依次尝试全部候选目录，找到首个包含 `sr_sessions` 表的可用 ClipFlow 数据库。
    pub fn open_best(override_dir: Option<&str>, lang: AppLang) -> Result<Self, String> {
        let candidates = discover_clipflow_candidates(override_dir);
        if candidates.is_empty() {
            return Err("未检测到 ClipFlow 数据库（chenocr.db）".to_string());
        }
        let mut last_err = String::new();
        for dir in candidates {
            match Self::open(dir, lang) {
                Ok(reader) => return Ok(reader),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }

    /// 严格只读打开指定目录下的 ClipFlow `chenocr.db`（WAL 并发读不锁写，零写入权限）。
    pub fn open(data_dir: PathBuf, lang: AppLang) -> Result<Self, String> {
        let db_file = data_dir.join("chenocr.db");
        if !db_file.is_file() {
            return Err(format!("未找到 ClipFlow 数据库：{}", db_file.display()));
        }
        let conn = open_sqlite_readonly_safe(&db_file)?;
        let has_sr: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='sr_sessions')",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| format!("检查屏幕时间表结构失败：{e}"))?
            != 0;
        if !has_sr {
            return Err("该数据库尚未包含屏幕时间数据表（sr_sessions）".to_string());
        }
        let categories_mtime = std::fs::metadata(data_dir.join("categories.json"))
            .and_then(|m| m.modified())
            .ok();
        let classifier = CategoryClassifier::load_from_dir(&data_dir, lang);
        Ok(Self {
            data_dir,
            conn,
            classifier,
            categories_mtime,
            lang,
            icon_cache: HashMap::new(),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn shrink_memory(&self) {
        let _ = self.conn.execute_batch("PRAGMA shrink_memory;");
    }

    pub fn set_lang(&mut self, lang: AppLang) {
        if self.lang != lang {
            self.lang = lang;
            self.classifier = CategoryClassifier::load_from_dir(&self.data_dir, lang);
        }
    }

    /// 微秒级检测 ClipFlow 进程是否向 WAL 提交了新事务；异常时向上暴露供调用方触发重连。
    pub fn data_version(&self) -> Result<u64, String> {
        self.conn
            .query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .map(|v| v as u64)
            .map_err(|e| format!("检测 WAL 版本失败：{e}"))
    }

    /// 检测 `categories.json` 是否被用户修改；若已变化自动重载分类规则与图标缓存并返回 `true`。
    pub fn check_categories_updated(&mut self) -> bool {
        let cur = std::fs::metadata(self.data_dir.join("categories.json"))
            .and_then(|m| m.modified())
            .ok();
        if cur != self.categories_mtime {
            self.categories_mtime = cur;
            self.classifier = CategoryClassifier::load_from_dir(&self.data_dir, self.lang);
            self.icon_cache.clear();
            return true;
        }
        false
    }

    pub fn reload_categories(&mut self) {
        self.categories_mtime = std::fs::metadata(self.data_dir.join("categories.json"))
            .and_then(|m| m.modified())
            .ok();
        self.classifier = CategoryClassifier::load_from_dir(&self.data_dir, self.lang);
        self.icon_cache.clear();
    }

    fn resolve_icon(&mut self, rel: Option<&str>) -> Option<Arc<Path>> {
        let rel = rel?.trim();
        if rel.is_empty() {
            return None;
        }
        if let Some(cached) = self.icon_cache.get(rel) {
            return cached.clone();
        }
        let full = self.data_dir.join(rel);
        let resolved: Option<Arc<Path>> = full.is_file().then(|| Arc::from(full.into_boxed_path()));
        self.icon_cache.insert(rel.to_string(), resolved.clone());
        resolved
    }

    /// 极轻量查询 `[start_date, end_date]` 内所有存在活跃记录的日期（供左侧迷你月历展示圆点与历史跳转，正确覆盖跨午夜会话）。
    pub fn query_active_days(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<HashSet<NaiveDate>, String> {
        if end_date < start_date {
            return Ok(HashSet::new());
        }
        let day_bounds = build_local_day_bounds(start_date, end_date);
        let range_start_ms = day_bounds[0].1;
        let range_end_ms = day_bounds[day_bounds.len() - 1].2;
        let lower_seek = range_start_ms.saturating_sub(SESSION_LOOKBACK_MS);

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT start_ms, end_ms
                 FROM sr_sessions
                 WHERE start_ms >= ?3
                   AND start_ms < ?2
                   AND end_ms > ?1
                   AND end_ms > start_ms
                   AND COALESCE(stage, '') != 'away'
                   AND COALESCE(source, '') != 'away'",
            )
            .map_err(|e| format!("查询活跃日期失败：{e}"))?;
        let rows = stmt
            .query_map(params![range_start_ms, range_end_ms, lower_seek], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(|e| format!("读取活跃日期失败：{e}"))?;
        let mut out = HashSet::new();
        for item in rows {
            let (s_ms, e_ms) = item.map_err(|e| format!("解析活跃日期失败：{e}"))?;
            let s = s_ms.max(range_start_ms);
            let e = e_ms.min(range_end_ms);
            if e <= s {
                continue;
            }
            let mut di = day_bounds.partition_point(|b| b.2 <= s);
            while di < day_bounds.len() && day_bounds[di].1 < e {
                out.insert(day_bounds[di].0);
                di += 1;
            }
        }
        Ok(out)
    }

    /// 查询数据库中最新一天有记录的历史日期（用于空日引导一键跳转）。
    pub fn latest_active_date(&self) -> Option<NaiveDate> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT start_ms FROM sr_sessions
                 WHERE (stage IS NULL OR stage != 'away')
                   AND (source IS NULL OR source != 'away')
                 ORDER BY start_ms DESC LIMIT 1",
            )
            .ok()?;
        let ts: i64 = stmt
            .query_row([], |r| r.get(0))
            .optional()
            .ok()
            .flatten()?;
        if ts <= 0 {
            return None;
        }
        Local
            .timestamp_millis_opt(ts)
            .earliest()
            .map(|dt| dt.date_naive())
    }

    /// 查询 `[start_date, end_date]`（含两端）每天的完整聚合数据（Hindsight 分桶 + 简洁版泳道与精确时刻）。
    pub fn query_range_days(
        &mut self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        bucket_mins: u16,
    ) -> Result<Vec<ScreenTimeDayData>, String> {
        let bucket_mins = normalize_bucket_mins(bucket_mins);
        let mut day_bounds: Vec<(NaiveDate, i64, i64)> = Vec::new();
        let mut cur_day = start_date;
        let mut cur_start = local_day_start_ms(cur_day);
        while cur_day <= end_date {
            let next_day = cur_day + Duration::days(1);
            let next_start = local_day_start_ms(next_day);
            day_bounds.push((cur_day, cur_start, next_start));
            cur_day = next_day;
            cur_start = next_start;
        }
        if day_bounds.is_empty() {
            return Ok(Vec::new());
        }
        let range_start_ms = day_bounds[0].1;
        let range_end_ms = day_bounds[day_bounds.len() - 1].2;
        let rows = self.fetch_raw_sessions(range_start_ms, range_end_ms)?;

        // O(R log D) 按预计算本地日边界分桶（零逐行系统时区调用）
        let mut by_day: Vec<Vec<usize>> = (0..day_bounds.len()).map(|_| Vec::new()).collect();
        for (idx, r) in rows.iter().enumerate() {
            let s = r.start_ms.max(range_start_ms);
            let e = r.end_ms.min(range_end_ms);
            if e <= s {
                continue;
            }
            let mut di = day_bounds.partition_point(|b| b.2 <= s);
            while di < day_bounds.len() && day_bounds[di].1 < e {
                by_day[di].push(idx);
                di += 1;
            }
        }

        let mut resolved_cache: HashMap<(i64, Option<i64>), ResolvedTitleInfo> = HashMap::new();
        let mut days_out = Vec::with_capacity(day_bounds.len());
        for (di, &(day, d_start, d_end)) in day_bounds.iter().enumerate() {
            let day_data = self.aggregate_day(
                day,
                d_start,
                d_end,
                bucket_mins,
                &rows,
                &by_day[di],
                &mut resolved_cache,
            );
            days_out.push(day_data);
        }
        Ok(days_out)
    }

    /// 高速查询 `[start_date, end_date]`（月视图 42 天 / 年视图 365 天）每日分类汇总：
    /// 单日会话在 SQL 层按 `(local_day, app_id, title_id, stage, source)` 预聚合（压缩 50–100× 行数），
    /// 跨本地午夜会话按重叠本地日精确切分归属，兼顾毫秒级速度与跨夜精确统计。
    pub fn query_daily_summaries(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<HashMap<NaiveDate, ScreenTimeDaySummary>, String> {
        if end_date < start_date {
            return Ok(HashMap::new());
        }
        let day_bounds = build_local_day_bounds(start_date, end_date);
        let range_start_ms = day_bounds[0].1;
        let range_end_ms = day_bounds[day_bounds.len() - 1].2;
        let lower_seek = range_start_ms.saturating_sub(SESSION_LOOKBACK_MS);

        let mut by_day: HashMap<NaiveDate, HashMap<String, (String, u32, i64)>> = HashMap::new();
        let classify_row = |exe_key: &str,
                            app_name: &str,
                            raw_title: &str,
                            sub_name: &str,
                            domain: Option<&str>,
                            stage: &str,
                            source: &str,
                            note: &str| {
            let eff_domain = domain
                .map(clean_host)
                .filter(|s| !s.is_empty())
                .or_else(|| infer_browser_domain(exe_key, app_name, raw_title, sub_name));
            let title_for_cls = if source == "manual" && !note.trim().is_empty() {
                note
            } else if !sub_name.is_empty() {
                sub_name
            } else {
                raw_title
            };
            self.classifier
                .classify(exe_key, eff_domain.as_deref(), title_for_cls, stage)
        };

        // 1. 同日会话走 SQL 预聚合快速路径
        {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT date(MAX(s.start_ms, ?1) / 1000, 'unixepoch', 'localtime') AS d_key,
                            COALESCE(NULLIF(TRIM(a.exe_key), ''), ''),
                            COALESCE(NULLIF(TRIM(a.display_name), ''), NULLIF(TRIM(a.exe_key), ''), ''),
                            COALESCE(t.raw_title, ''),
                            COALESCE(t.subwindow_name, ''),
                            t.domain,
                            COALESCE(s.stage, 'browse'),
                            COALESCE(s.source, 'auto'),
                            COALESCE(s.manual_note, ''),
                            SUM(MIN(s.end_ms, ?2) - MAX(s.start_ms, ?1)) AS dur_ms
                     FROM sr_sessions s
                     LEFT JOIN sr_apps a ON a.id = s.app_id
                     LEFT JOIN sr_title_dict t ON t.id = s.title_id
                     WHERE s.start_ms >= ?3
                       AND s.start_ms < ?2
                       AND s.end_ms > ?1
                       AND s.end_ms > s.start_ms
                       AND COALESCE(s.stage, '') != 'away'
                       AND COALESCE(s.source, '') != 'away'
                       AND date(MAX(s.start_ms, ?1) / 1000, 'unixepoch', 'localtime')
                           = date((MIN(s.end_ms, ?2) - 1) / 1000, 'unixepoch', 'localtime')
                     GROUP BY d_key, s.app_id, s.title_id, s.stage, s.source, s.manual_note",
                )
                .map_err(|e| format!("预编译日汇总查询失败：{e}"))?;

            let iter = stmt
                .query_map(params![range_start_ms, range_end_ms, lower_seek], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                })
                .map_err(|e| format!("执行日汇总查询失败：{e}"))?;

            for item in iter {
                let (d_opt, exe_key, app_name, raw_title, sub_name, domain, stage, source, note, dur) =
                    item.map_err(|e| format!("读取日汇总行失败：{e}"))?;
                if dur <= 0 {
                    continue;
                }
                let Some(d_str) = d_opt else {
                    continue;
                };
                let Ok(d) = NaiveDate::parse_from_str(&d_str, "%Y-%m-%d") else {
                    continue;
                };
                if d < start_date || d > end_date {
                    continue;
                }
                let meta = classify_row(
                    &exe_key,
                    &app_name,
                    &raw_title,
                    &sub_name,
                    domain.as_deref(),
                    &stage,
                    &source,
                    &note,
                );
                let day_map = by_day.entry(d).or_default();
                let entry = day_map
                    .entry(meta.id.clone())
                    .or_insert_with(|| (meta.name.clone(), meta.color_hex, 0));
                entry.2 += dur;
            }
        }

        // 2. 跨本地午夜会话按每个重叠本地日精确切分
        {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT MAX(s.start_ms, ?1),
                            MIN(s.end_ms, ?2),
                            COALESCE(NULLIF(TRIM(a.exe_key), ''), ''),
                            COALESCE(NULLIF(TRIM(a.display_name), ''), NULLIF(TRIM(a.exe_key), ''), ''),
                            COALESCE(t.raw_title, ''),
                            COALESCE(t.subwindow_name, ''),
                            t.domain,
                            COALESCE(s.stage, 'browse'),
                            COALESCE(s.source, 'auto'),
                            COALESCE(s.manual_note, '')
                     FROM sr_sessions s
                     LEFT JOIN sr_apps a ON a.id = s.app_id
                     LEFT JOIN sr_title_dict t ON t.id = s.title_id
                     WHERE s.start_ms >= ?3
                       AND s.start_ms < ?2
                       AND s.end_ms > ?1
                       AND s.end_ms > s.start_ms
                       AND COALESCE(s.stage, '') != 'away'
                       AND COALESCE(s.source, '') != 'away'
                       AND date(MAX(s.start_ms, ?1) / 1000, 'unixepoch', 'localtime')
                           != date((MIN(s.end_ms, ?2) - 1) / 1000, 'unixepoch', 'localtime')",
                )
                .map_err(|e| format!("预编译跨午夜日汇总查询失败：{e}"))?;

            let iter = stmt
                .query_map(params![range_start_ms, range_end_ms, lower_seek], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                })
                .map_err(|e| format!("执行跨午夜日汇总查询失败：{e}"))?;

            for item in iter {
                let (s, e, exe_key, app_name, raw_title, sub_name, domain, stage, source, note) =
                    item.map_err(|e| format!("读取跨午夜日汇总行失败：{e}"))?;
                if e <= s {
                    continue;
                }
                let meta = classify_row(
                    &exe_key,
                    &app_name,
                    &raw_title,
                    &sub_name,
                    domain.as_deref(),
                    &stage,
                    &source,
                    &note,
                );
                let mut di = day_bounds.partition_point(|b| b.2 <= s);
                while di < day_bounds.len() && day_bounds[di].1 < e {
                    let (day, d_start, d_end) = day_bounds[di];
                    let seg_dur = e.min(d_end) - s.max(d_start);
                    if seg_dur > 0 {
                        let day_map = by_day.entry(day).or_default();
                        let entry = day_map
                            .entry(meta.id.clone())
                            .or_insert_with(|| (meta.name.clone(), meta.color_hex, 0));
                        entry.2 += seg_dur;
                    }
                    di += 1;
                }
            }
        }

        let mut out = HashMap::with_capacity(by_day.len());
        for (date, cat_map) in by_day {
            let mut categories: Vec<CategoryShare> = cat_map
                .into_iter()
                .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                    category_id,
                    name,
                    color_hex,
                    duration_ms,
                })
                .collect();
            categories.sort_by(|a, b| {
                b.duration_ms
                    .cmp(&a.duration_ms)
                    .then_with(|| a.category_id.cmp(&b.category_id))
            });
            let total_active_ms: i64 = categories
                .iter()
                .map(|c| c.duration_ms)
                .sum::<i64>()
                .min(24 * 3_600_000);
            out.insert(
                date,
                ScreenTimeDaySummary {
                    date,
                    total_active_ms,
                    categories,
                },
            );
        }
        Ok(out)
    }

    fn fetch_raw_sessions(&self, start_ms: i64, end_ms: i64) -> Result<Vec<RawSessionRow>, String> {
        let lower_seek = start_ms.saturating_sub(SESSION_LOOKBACK_MS);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT s.id, s.start_ms, s.end_ms, COALESCE(s.app_id, 0), s.title_id,
                        COALESCE(NULLIF(TRIM(a.exe_key), ''), ''),
                        COALESCE(NULLIF(TRIM(a.display_name), ''), NULLIF(TRIM(a.exe_key), ''), ''),
                        a.icon_rel_path,
                        COALESCE(t.raw_title, ''),
                        COALESCE(t.subwindow_name, ''),
                        t.domain,
                        t.git_repo,
                        COALESCE(s.stage, 'browse'),
                        COALESCE(s.source, 'auto'),
                        s.manual_note
                 FROM sr_sessions s
                 LEFT JOIN sr_apps a ON a.id = s.app_id
                 LEFT JOIN sr_title_dict t ON t.id = s.title_id
                 WHERE s.start_ms >= ?3
                   AND s.start_ms < ?2
                   AND s.end_ms > ?1
                 ORDER BY s.start_ms ASC, s.id ASC",
            )
            .map_err(|e| format!("预编译屏幕时间查询失败：{e}"))?;

        let iter = stmt
            .query_map(params![start_ms, end_ms, lower_seek], |row| {
                Ok(RawSessionRow {
                    id: row.get(0)?,
                    start_ms: row.get(1)?,
                    end_ms: row.get(2)?,
                    app_id: row.get(3)?,
                    title_id: row.get(4)?,
                    exe_key: row.get(5)?,
                    display_name: row.get(6)?,
                    icon_rel_path: row.get(7)?,
                    raw_title: row.get(8)?,
                    subwindow_name: row.get(9)?,
                    domain: row.get(10)?,
                    git_repo: row.get(11)?,
                    stage: row.get(12)?,
                    source: row.get(13)?,
                    manual_note: row.get(14)?,
                })
            })
            .map_err(|e| format!("查询屏幕时间会话失败：{e}"))?;

        let mut out = Vec::new();
        for item in iter {
            let r = item.map_err(|e| format!("读取屏幕时间会话行失败：{e}"))?;
            if r.end_ms > r.start_ms {
                out.push(r);
            }
        }
        Ok(out)
    }

    fn resolve_title_info(r: &RawSessionRow, lang: AppLang) -> ResolvedTitleInfo {
        let is_manual = r.source == "manual";
        let manual_note_trimmed = r
            .manual_note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty());
        let display_name = if !r.display_name.is_empty() {
            r.display_name.clone()
        } else if is_manual {
            manual_note_trimmed
                .map(ToString::to_string)
                .unwrap_or_else(|| match lang {
                    AppLang::Zh => "离线活动".to_string(),
                    AppLang::Ja => "オフライン活動".to_string(),
                })
        } else {
            match lang {
                AppLang::Zh => "未知应用".to_string(),
                AppLang::Ja => "不明なアプリ".to_string(),
            }
        };

        let is_browser = is_browser_exe(&r.exe_key);

        // 每条唯一 (app_id, title_id) 仅清洗一次 subwindow_name / raw_title（延迟清洗 raw_title，彻底消除 4× 重复清洗）
        let sub_clean = if !r.subwindow_name.is_empty()
            && (manual_note_trimmed.is_none() || (is_browser && r.domain.is_none()))
        {
            clean_window_title_text(&r.subwindow_name, &display_name)
        } else {
            String::new()
        };
        let sub_usable = !sub_clean.is_empty() && !is_transient_title(&sub_clean);

        let mut raw_clean_cache: Option<String> = None;
        let eff_domain = r
            .domain
            .as_deref()
            .map(clean_host)
            .filter(|d| !d.is_empty())
            .or_else(|| {
                if !is_browser {
                    return None;
                }
                if !sub_clean.is_empty()
                    && let Some(d) = infer_domain_from_title(&sub_clean) {
                        return Some(d);
                    }
                if !r.raw_title.is_empty() {
                    let rc = clean_window_title_text(&r.raw_title, &display_name);
                    let dom = if !rc.is_empty() {
                        infer_domain_from_title(&rc)
                    } else {
                        None
                    };
                    raw_clean_cache = Some(rc);
                    return dom;
                }
                None
            });

        let ws_name = r
            .git_repo
            .as_deref()
            .map(str::trim)
            .filter(|g| {
                if g.chars().count() < 2
                    || g.ends_with("...")
                    || g.ends_with('…')
                    || g.contains("://")
                    || g.contains('/')
                    || g.contains('\\')
                {
                    return false;
                }
                let app_t = display_name.trim();
                let exe_t = r.exe_key.trim();
                let exe_stem = exe_t
                    .strip_suffix(".exe")
                    .or_else(|| exe_t.strip_suffix(".EXE"))
                    .unwrap_or(exe_t);
                (app_t.is_empty() || !g.eq_ignore_ascii_case(app_t))
                    && (exe_stem.is_empty() || !g.eq_ignore_ascii_case(exe_stem))
            })
            .map(ToString::to_string)
            .or_else(|| extract_slash_workspace(&r.exe_key, &r.raw_title))
            .or_else(|| extract_slash_workspace(&r.exe_key, &r.subwindow_name));

        let clean_title = if let Some(note) = manual_note_trimmed {
            truncate_chars(note, 52)
        } else {
            let cand = if sub_usable {
                sub_clean
            } else {
                let rc = raw_clean_cache.take().unwrap_or_else(|| {
                    if r.raw_title.is_empty() {
                        String::new()
                    } else {
                        clean_window_title_text(&r.raw_title, &display_name)
                    }
                });
                if !rc.is_empty() && !is_transient_title(&rc) {
                    rc
                } else {
                    String::new()
                }
            };
            let stripped = ws_name
                .as_deref()
                .map(|w| strip_slash_workspace_prefix(&cand, w).to_string())
                .unwrap_or(cand);
            if !stripped.is_empty() && !stripped.eq_ignore_ascii_case(&display_name) {
                truncate_chars(&stripped, 52)
            } else if let Some(ref d) = eff_domain {
                friendly_site_name(d)
            } else {
                display_name.clone()
            }
        };

        let app_key = if is_manual {
            format!("manual:{}", display_name.to_ascii_lowercase())
        } else if !r.exe_key.is_empty() {
            r.exe_key.to_ascii_lowercase()
        } else {
            display_name.to_ascii_lowercase()
        };

        let title_distinct =
            !clean_title.is_empty() && !clean_title.eq_ignore_ascii_case(&display_name);

        let (thread_key, thread_name) = if let Some(ref dom) = eff_domain {
            (format!("site:{dom}"), friendly_site_name(dom))
        } else if let Some(ref ws) = ws_name {
            (format!("repo:{}", ws.to_ascii_lowercase()), ws.clone())
        } else if is_manual {
            (
                format!("manual:{}", display_name.to_ascii_lowercase()),
                display_name.clone(),
            )
        } else {
            (format!("app:{app_key}"), display_name.clone())
        };
        let color_index = stable_thread_color_index(&thread_key);

        ResolvedTitleInfo {
            display_name,
            app_key,
            eff_domain,
            clean_title,
            title_distinct,
            thread_key,
            thread_name,
            color_index,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn aggregate_day(
        &mut self,
        date: NaiveDate,
        day_start_ms: i64,
        day_end_ms: i64,
        bucket_mins: u16,
        all_rows: &[RawSessionRow],
        day_indices: &[usize],
        resolved_cache: &mut HashMap<(i64, Option<i64>), ResolvedTitleInfo>,
    ) -> ScreenTimeDayData {
        let bucket_count = 1440usize.div_ceil(bucket_mins as usize);
        let lang = self.lang;

        #[derive(Default)]
        struct AppAcc {
            app_id: i64,
            exe_key: String,
            display_name: String,
            icon_rel: Option<String>,
            cat_ms: HashMap<String, i64>,
            duration_ms: i64,
            domains: HashMap<String, i64>,
            titles: HashMap<String, i64>,
        }

        #[derive(Default)]
        struct BucketAcc {
            active_ms: i64,
            has_manual: bool,
            cat_ms: HashMap<String, (String, u32, i64)>,
            apps: HashMap<String, AppAcc>,
            titles: HashMap<String, i64>,
        }

        struct ThreadAcc {
            key: String,
            name: String,
            color_index: usize,
            icon_rel: Option<String>,
            domain: Option<String>,
            duration_ms: i64,
            cat_ms: HashMap<String, (String, u32, i64)>,
        }

        let mut buckets: Vec<BucketAcc> = (0..bucket_count).map(|_| BucketAcc::default()).collect();
        let mut day_cat_totals: HashMap<String, (String, u32, i64)> = HashMap::new();
        let mut active_intervals: Vec<(i64, i64)> = Vec::with_capacity(day_indices.len());
        let mut explicit_aways: Vec<(i64, i64)> = Vec::new();
        let mut thread_map: HashMap<String, ThreadAcc> = HashMap::new();
        let mut moments: Vec<DayMoment> = Vec::new();
        let mut last_moment_by_thread: HashMap<String, usize> = HashMap::new();
        let mut longest_session_ms: Vec<i64> = Vec::new();

        for &idx in day_indices {
            let r = &all_rows[idx];
            let s = r.start_ms.max(day_start_ms);
            let e = r.end_ms.min(day_end_ms);
            if e <= s {
                continue;
            }
            if r.stage == "away" || r.source == "away" {
                if e - s >= 5 * 60_000 {
                    explicit_aways.push((s, e));
                }
                continue;
            }

            let is_manual = r.source == "manual";
            let has_manual_note = r
                .manual_note
                .as_deref()
                .is_some_and(|n| !n.trim().is_empty());

            let ad_hoc: ResolvedTitleInfo;
            let info: &ResolvedTitleInfo = if !is_manual && !has_manual_note {
                resolved_cache
                    .entry((r.app_id, r.title_id))
                    .or_insert_with(|| Self::resolve_title_info(r, lang))
            } else {
                ad_hoc = Self::resolve_title_info(r, lang);
                &ad_hoc
            };

            let display_name = info.display_name.as_str();
            let app_key = info.app_key.as_str();
            let eff_domain = info.eff_domain.as_deref();
            let clean_title = info.clean_title.as_str();
            let title_distinct = info.title_distinct;
            let thread_key = info.thread_key.as_str();
            let thread_name = info.thread_name.as_str();
            let color_index = info.color_index;

            let title_for_cls = if !clean_title.is_empty() {
                clean_title
            } else {
                r.raw_title.as_str()
            };
            let meta = self
                .classifier
                .classify(&r.exe_key, eff_domain, title_for_cls, &r.stage);
            let meta_id = meta.id.as_str();
            let meta_name = meta.name.as_str();
            let meta_color = meta.color_hex;

            let seg_dur = e - s;
            active_intervals.push((s, e));
            if let Some(entry) = day_cat_totals.get_mut(meta_id) {
                entry.2 += seg_dur;
            } else {
                day_cat_totals.insert(
                    meta_id.to_string(),
                    (meta_name.to_string(), meta_color, seg_dur),
                );
            }

            // 1. 按本地墙钟分钟映射（DST 23h/25h 零偏移零丢块）
            let start_min_f = ms_to_local_min_f(s, day_start_ms, day_end_ms);
            let end_min_f = ms_to_local_min_f(e, day_start_ms, day_end_ms).max(start_min_f + 0.02);

            let first_b = ((start_min_f.floor() as usize) / bucket_mins as usize)
                .min(bucket_count.saturating_sub(1));
            let last_b = (((end_min_f - 0.001).max(start_min_f).floor() as usize)
                / bucket_mins as usize)
                .min(bucket_count.saturating_sub(1));

            let total_span_mins = (end_min_f - start_min_f).max(0.001);
            for (b_idx, b) in buckets
                .iter_mut()
                .enumerate()
                .take(last_b + 1)
                .skip(first_b)
            {
                let b_s = (b_idx * bucket_mins as usize) as f32;
                let b_e = ((b_idx + 1) * bucket_mins as usize).min(1440) as f32;
                let ov_mins = (end_min_f.min(b_e) - start_min_f.max(b_s)).max(0.0);
                let ov = ((ov_mins / total_span_mins) * seg_dur as f32).round() as i64;
                if ov <= 0 {
                    continue;
                }
                b.active_ms += ov;
                if is_manual {
                    b.has_manual = true;
                }
                if let Some(ce) = b.cat_ms.get_mut(meta_id) {
                    ce.2 += ov;
                } else {
                    b.cat_ms.insert(
                        meta_id.to_string(),
                        (meta_name.to_string(), meta_color, ov),
                    );
                }
                if title_distinct {
                    if let Some(te) = b.titles.get_mut(clean_title) {
                        *te += ov;
                    } else {
                        b.titles.insert(clean_title.to_string(), ov);
                    }
                }

                let app_acc = if let Some(existing) = b.apps.get_mut(app_key) {
                    existing
                } else {
                    b.apps.entry(app_key.to_string()).or_insert_with(|| AppAcc {
                        app_id: r.app_id,
                        exe_key: r.exe_key.clone(),
                        display_name: display_name.to_string(),
                        icon_rel: r.icon_rel_path.clone(),
                        cat_ms: HashMap::new(),
                        duration_ms: 0,
                        domains: HashMap::new(),
                        titles: HashMap::new(),
                    })
                };
                if app_acc.icon_rel.is_none() && r.icon_rel_path.is_some() {
                    app_acc.icon_rel = r.icon_rel_path.clone();
                }
                app_acc.duration_ms += ov;
                if let Some(ce) = app_acc.cat_ms.get_mut(meta_id) {
                    *ce += ov;
                } else {
                    app_acc.cat_ms.insert(meta_id.to_string(), ov);
                }
                if let Some(dom) = eff_domain {
                    if let Some(de) = app_acc.domains.get_mut(dom) {
                        *de += ov;
                    } else {
                        app_acc.domains.insert(dom.to_string(), ov);
                    }
                }
                if title_distinct {
                    if let Some(te) = app_acc.titles.get_mut(clean_title) {
                        *te += ov;
                    } else {
                        app_acc.titles.insert(clean_title.to_string(), ov);
                    }
                }
            }

            // 2. 简洁版并行泳道 Thread 归类（site > repo > manual > app）
            let t_entry = if let Some(existing) = thread_map.get_mut(thread_key) {
                existing
            } else {
                thread_map.entry(thread_key.to_string()).or_insert_with(|| ThreadAcc {
                    key: thread_key.to_string(),
                    name: thread_name.to_string(),
                    color_index,
                    icon_rel: r.icon_rel_path.clone(),
                    domain: eff_domain.map(ToString::to_string),
                    duration_ms: 0,
                    cat_ms: HashMap::new(),
                })
            };
            t_entry.duration_ms += seg_dur;
            if t_entry.icon_rel.is_none() && r.icon_rel_path.is_some() {
                t_entry.icon_rel = r.icon_rel_path.clone();
            }
            if let Some(ce) = t_entry.cat_ms.get_mut(meta_id) {
                ce.2 += seg_dur;
            } else {
                t_entry.cat_ms.insert(
                    meta_id.to_string(),
                    (meta_name.to_string(), meta_color, seg_dur),
                );
            }

            // 紧邻 1.5 分钟内同主题微会话合并为一个基础 Moment，兼顾精确度与流畅度
            let can_append = last_moment_by_thread.get(thread_key).copied().filter(|&mi| {
                let prev = &moments[mi];
                let gap = start_min_f - prev.end_min_f;
                let span = end_min_f.max(prev.end_min_f) - prev.start_min_f;
                let same_title = prev.title.eq_ignore_ascii_case(clean_title)
                    || prev.title.eq_ignore_ascii_case(display_name)
                    || clean_title.eq_ignore_ascii_case(display_name);
                (-0.15..=1.5).contains(&gap) && span <= 30.0 && (same_title || gap <= 0.35)
            });

            if let Some(mi) = can_append {
                let prev = &mut moments[mi];
                prev.end_min_f = prev.end_min_f.max(end_min_f);
                prev.duration_ms += seg_dur;
                prev.session_count += 1;
                if seg_dur > longest_session_ms[mi] && !clean_title.is_empty() {
                    longest_session_ms[mi] = seg_dur;
                    prev.title = clean_title.to_string();
                }
            } else {
                let cat_id_owned = meta_id.to_string();
                let cat_name_owned = meta_name.to_string();
                let thread_key_owned = thread_key.to_string();
                let thread_name_owned = thread_name.to_string();
                let clean_title_owned = clean_title.to_string();
                let display_name_owned = display_name.to_string();
                let eff_domain_owned = eff_domain.map(ToString::to_string);
                let icon_path = self.resolve_icon(r.icon_rel_path.as_deref());
                let new_i = moments.len();
                last_moment_by_thread.insert(thread_key_owned.clone(), new_i);
                longest_session_ms.push(seg_dur);
                moments.push(DayMoment {
                    id: r.id,
                    date,
                    thread_key: thread_key_owned,
                    thread_name: thread_name_owned,
                    color_index,
                    start_min_f,
                    end_min_f,
                    duration_ms: seg_dur,
                    title: clean_title_owned,
                    app_name: display_name_owned,
                    exe_key: r.exe_key.clone(),
                    icon_path,
                    domain: eff_domain_owned,
                    category_id: cat_id_owned,
                    category_name: cat_name_owned,
                    category_color: meta_color,
                    session_count: 1,
                });
            }
        }

        // 用区间并集计算无重叠活跃总时长与起止时刻
        let (day_total_ms, first_active_min, last_active_min, computed_gaps) =
            compute_union_stats_and_gaps(&mut active_intervals, &explicit_aways, day_start_ms, day_end_ms);

        // 决定每个桶的主导分类并合并相邻同分类块（采用 5s 阈值 + 稀疏历史日兜底，绝不把有记录的历史日过滤成空白）
        let build_blocks_with_min = |reader: &mut Self, buckets_owned: Vec<BucketAcc>, min_ms: i64| -> Vec<ScreenTimeBlock> {
            struct PendingBlock {
                start_b: usize,
                end_b: usize,
                dom_id: String,
                dom_name: String,
                dom_color: u32,
                active_ms: i64,
                cat_ms: HashMap<String, (String, u32, i64)>,
                apps: HashMap<String, AppAcc>,
                titles: HashMap<String, i64>,
            }

            let mut merged: Vec<PendingBlock> = Vec::new();
            for (b_idx, b) in buckets_owned.into_iter().enumerate() {
                if b.active_ms <= 0 || (!b.has_manual && b.active_ms < min_ms) {
                    continue;
                }
                let Some((dom_id, (dom_name, dom_color, _))) = b
                    .cat_ms
                    .iter()
                    .max_by(|(id_a, (_, _, ms_a)), (id_b, (_, _, ms_b))| {
                        ms_a.cmp(ms_b).then_with(|| id_b.cmp(id_a))
                    })
                    .map(|(id, (name, col, ms))| (id.clone(), (name.clone(), *col, *ms)))
                else {
                    continue;
                };

                let bucket_cap = (bucket_mins as i64) * 60_000;
                let clamped_active = b.active_ms.min(bucket_cap);

                let can_merge = merged
                    .last()
                    .is_some_and(|prev| prev.end_b + 1 == b_idx && prev.dom_id == dom_id);

                if can_merge {
                    let prev = merged.last_mut().unwrap();
                    prev.end_b = b_idx;
                    prev.active_ms += clamped_active;
                    for (cid, (cname, ccol, cms)) in b.cat_ms {
                        prev.cat_ms
                            .entry(cid)
                            .and_modify(|e| e.2 += cms)
                            .or_insert((cname, ccol, cms));
                    }
                    for (t, tms) in b.titles {
                        *prev.titles.entry(t).or_insert(0) += tms;
                    }
                    for (akey, aacc) in b.apps {
                        match prev.apps.entry(akey) {
                            std::collections::hash_map::Entry::Vacant(vac) => {
                                vac.insert(aacc);
                            }
                            std::collections::hash_map::Entry::Occupied(mut occ) => {
                                let target = occ.get_mut();
                                if target.icon_rel.is_none() && aacc.icon_rel.is_some() {
                                    target.icon_rel = aacc.icon_rel;
                                }
                                target.duration_ms += aacc.duration_ms;
                                for (cid, cms) in aacc.cat_ms {
                                    *target.cat_ms.entry(cid).or_insert(0) += cms;
                                }
                                for (dom, dms) in aacc.domains {
                                    *target.domains.entry(dom).or_insert(0) += dms;
                                }
                                for (t, tms) in aacc.titles {
                                    *target.titles.entry(t).or_insert(0) += tms;
                                }
                            }
                        }
                    }
                } else {
                    merged.push(PendingBlock {
                        start_b: b_idx,
                        end_b: b_idx,
                        dom_id,
                        dom_name,
                        dom_color,
                        active_ms: clamped_active,
                        cat_ms: b.cat_ms,
                        apps: b.apps,
                        titles: b.titles,
                    });
                }
            }

            let mut blocks = Vec::with_capacity(merged.len());
            for mb in merged {
                let start_min = ((mb.start_b as u16) * bucket_mins).min(1440);
                let end_min = (((mb.end_b + 1) as u16) * bucket_mins).min(1440);
                let mut categories: Vec<CategoryShare> = mb
                    .cat_ms
                    .into_iter()
                    .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                        category_id,
                        name,
                        color_hex,
                        duration_ms,
                    })
                    .collect();
                categories.sort_by(|a, b| {
                    b.duration_ms
                        .cmp(&a.duration_ms)
                        .then_with(|| a.category_id.cmp(&b.category_id))
                });

                let mut apps: Vec<AppUsage> = Vec::with_capacity(mb.apps.len());
                for (_, aacc) in mb.apps {
                    if aacc.duration_ms < 1_000 {
                        continue;
                    }
                    let best_cat_id = aacc
                        .cat_ms
                        .into_iter()
                        .max_by(|(ia, ma), (ib, mb_v)| ma.cmp(mb_v).then_with(|| ib.cmp(ia)))
                        .map(|(id, _)| id)
                        .unwrap_or_else(|| mb.dom_id.clone());
                    let (cat_name, cat_color) = reader
                        .classifier
                        .cat_by_id(&best_cat_id)
                        .map(|m| (m.name.clone(), m.color_hex))
                        .unwrap_or_else(|| (mb.dom_name.clone(), mb.dom_color));
                    let icon_path = reader.resolve_icon(aacc.icon_rel.as_deref());
                    let mut domains: Vec<DomainUsage> = aacc
                        .domains
                        .into_iter()
                        .filter(|(_, ms)| *ms >= 1_000)
                        .map(|(domain, duration_ms)| DomainUsage {
                            friendly_name: friendly_site_name(&domain),
                            domain,
                            duration_ms,
                        })
                        .collect();
                    domains.sort_by(|a, b| {
                        b.duration_ms
                            .cmp(&a.duration_ms)
                            .then_with(|| a.domain.cmp(&b.domain))
                    });
                    let primary_title = aacc
                        .titles
                        .into_iter()
                        .max_by(|(ta, ma), (tb, mb_v)| ma.cmp(mb_v).then_with(|| tb.cmp(ta)))
                        .map(|(t, _)| t);
                    let browser = is_browser_exe(&aacc.exe_key);
                    apps.push(AppUsage {
                        app_id: aacc.app_id,
                        exe_key: aacc.exe_key,
                        display_name: aacc.display_name,
                        icon_path,
                        category_id: best_cat_id,
                        category_name: cat_name,
                        category_color: cat_color,
                        duration_ms: aacc.duration_ms,
                        is_browser: browser,
                        domains,
                        primary_title,
                    });
                }
                apps.sort_by(|a, b| {
                    b.duration_ms
                        .cmp(&a.duration_ms)
                        .then_with(|| a.exe_key.cmp(&b.exe_key))
                        .then_with(|| a.display_name.cmp(&b.display_name))
                });
                let primary_title = mb
                    .titles
                    .into_iter()
                    .max_by(|(ta, ma), (tb, mb_v)| ma.cmp(mb_v).then_with(|| tb.cmp(ta)))
                    .map(|(t, _)| t);

                blocks.push(ScreenTimeBlock {
                    date,
                    start_min,
                    end_min,
                    dominant_cat_id: mb.dom_id,
                    dominant_cat_name: mb.dom_name,
                    dominant_color: mb.dom_color,
                    active_ms: mb.active_ms,
                    categories,
                    apps,
                    primary_title,
                });
            }
            blocks
        };

        let has_standard_bucket = buckets.iter().any(|b| {
            b.active_ms > 0
                && (b.has_manual || b.active_ms >= EPHEMERAL_GLANCE_MS)
                && !b.cat_ms.is_empty()
        });
        let min_ms = if has_standard_bucket || day_total_ms <= 0 {
            EPHEMERAL_GLANCE_MS
        } else {
            1
        };
        let blocks = build_blocks_with_min(self, buckets, min_ms);

        // 构建确定性排序的线程泳道汇总
        let mut threads: Vec<DayThreadSummary> = Vec::with_capacity(thread_map.len());
        for (_, t) in thread_map {
            let icon_path = self.resolve_icon(t.icon_rel.as_deref());
            let (cat_id, (cat_name, cat_color, _)) = t
                .cat_ms
                .into_iter()
                .max_by(|(ia, (_, _, ma)), (ib, (_, _, mb_v))| {
                    ma.cmp(mb_v).then_with(|| ib.cmp(ia))
                })
                .unwrap_or_else(|| ("utilities".into(), ("效率与系统".into(), 0x8B93A3, 0)));
            threads.push(DayThreadSummary {
                key: t.key,
                name: t.name,
                color_index: t.color_index,
                icon_path,
                domain: t.domain,
                duration_ms: t.duration_ms,
                category_id: cat_id,
                category_name: cat_name,
                category_color: cat_color,
            });
        }
        threads.sort_by(|a, b| {
            b.duration_ms
                .cmp(&a.duration_ms)
                .then_with(|| a.key.cmp(&b.key))
        });
        // 仅在当天存在 >=5s 正式主题时过滤 <5s 瞬时 Alt-Tab 幽灵主题（稀疏日完整保留）
        if threads.iter().any(|t| t.duration_ms >= EPHEMERAL_GLANCE_MS) {
            threads.retain(|t| t.duration_ms >= EPHEMERAL_GLANCE_MS);
        }

        let mut day_categories: Vec<CategoryShare> = day_cat_totals
            .into_iter()
            .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                category_id,
                name,
                color_hex,
                duration_ms,
            })
            .collect();
        day_categories.sort_by(|a, b| {
            b.duration_ms
                .cmp(&a.duration_ms)
                .then_with(|| a.category_id.cmp(&b.category_id))
        });

        ScreenTimeDayData {
            date,
            total_active_ms: day_total_ms,
            categories: day_categories,
            blocks,
            threads,
            moments,
            away_gaps: computed_gaps,
            first_active_min,
            last_active_min,
        }
    }

    /// 查询 `[start_date, end_date]` 导出窗口内最新活跃非离开会话的结束时间戳（毫秒，裁剪至窗口右边界）。
    fn query_latest_active_end_ms(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Option<i64> {
        let range_start_ms = local_day_start_ms(start_date);
        let range_end_ms = local_day_start_ms(end_date + Duration::days(1));
        let lower_seek = range_start_ms.saturating_sub(SESSION_LOOKBACK_MS);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT MAX(MIN(end_ms, ?2))
                 FROM sr_sessions
                 WHERE start_ms >= ?3
                   AND start_ms < ?2
                   AND end_ms > ?1
                   AND end_ms > start_ms
                   AND COALESCE(stage, '') != 'away'
                   AND COALESCE(source, '') != 'away'",
            )
            .ok()?;
        let ts: Option<i64> = stmt
            .query_row(params![range_start_ms, range_end_ms, lower_seek], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten()?;
        ts.filter(|&ms| ms > 0)
    }

    /// 导出跨端同步用的紧凑屏幕时间快照（最近 365 天每日汇总 + 最近 30 天完整分桶与泳道详情）。
    /// 始终保留清洗后的标题（<=52 字符）、应用名、域名与分类，绝不导出本机文件系统路径（如 `icon_path`）。
    pub fn build_sync_snapshot(
        &mut self,
        today: NaiveDate,
        source_device: &str,
    ) -> Result<ScreenTimeSyncSnapshot, String> {
        let summary_start = today - Duration::days((SCREEN_TIME_SYNC_SUMMARY_DAYS - 1) as i64);
        let detail_start = today - Duration::days((SCREEN_TIME_SYNC_DETAIL_DAYS - 1) as i64);

        let summary_map = self.query_daily_summaries(summary_start, today)?;
        let detail_days = self.query_range_days(detail_start, today, 15)?;

        let detail_by_date: BTreeMap<NaiveDate, ScreenTimeDayData> = detail_days
            .into_iter()
            .filter(|d| d.total_active_ms > 0)
            .map(|d| (d.date, d))
            .collect();

        let mut all_dates: BTreeSet<NaiveDate> = BTreeSet::new();
        for (&date, sum) in &summary_map {
            if date < detail_start && sum.total_active_ms > 0 {
                all_dates.insert(date);
            }
        }
        for &date in detail_by_date.keys() {
            all_dates.insert(date);
        }

        let mut categories: Vec<SyncCategoryEntry> = Vec::new();
        let mut cat_lookup: HashMap<String, u16> = HashMap::new();
        let mut apps: Vec<SyncAppEntry> = Vec::new();
        let mut app_lookup: HashMap<(String, String), u16> = HashMap::new();
        let mut threads: Vec<SyncThreadEntry> = Vec::new();
        let mut thread_lookup: HashMap<String, u16> = HashMap::new();

        let mut intern_cat = |id: &str, name: &str, color: u32| -> u16 {
            if let Some(&idx) = cat_lookup.get(id) {
                return idx;
            }
            if categories.len() >= (u16::MAX as usize) {
                return 0;
            }
            let idx = categories.len() as u16;
            categories.push(SyncCategoryEntry {
                id: id.to_string(),
                name: name.to_string(),
                color,
            });
            cat_lookup.insert(id.to_string(), idx);
            idx
        };

        let mut intern_app = |exe: &str, name: &str, cat: u16, browser: bool| -> u16 {
            let key = (exe.to_ascii_lowercase(), name.to_string());
            if let Some(&idx) = app_lookup.get(&key) {
                return idx;
            }
            if apps.len() >= (SYNC_NONE_APP as usize) {
                return SYNC_NONE_APP;
            }
            let idx = apps.len() as u16;
            apps.push(SyncAppEntry {
                exe: exe.to_string(),
                name: name.to_string(),
                cat,
                browser,
            });
            app_lookup.insert(key, idx);
            idx
        };

        let mut intern_thread = |key: &str,
                                 name: &str,
                                 cat: u16,
                                 color_idx: u8,
                                 domain: Option<String>|
         -> Option<u16> {
            if let Some(&idx) = thread_lookup.get(key) {
                return Some(idx);
            }
            if threads.len() >= (u16::MAX as usize) {
                return None;
            }
            let idx = threads.len() as u16;
            threads.push(SyncThreadEntry {
                key: key.to_string(),
                name: name.to_string(),
                cat,
                color_idx,
                domain,
            });
            thread_lookup.insert(key.to_string(), idx);
            Some(idx)
        };

        let ms_to_sec = |ms: i64| -> u32 {
            if ms <= 0 {
                0
            } else {
                ((ms + 500) / 1000).clamp(1, u32::MAX as i64) as u32
            }
        };
        let min_f_to_tenths = |m: f32| -> u16 { (m * 10.0).round().clamp(0.0, 14400.0) as u16 };

        let mut summaries: Vec<SyncDaySummary> = Vec::with_capacity(all_dates.len());
        let mut days: Vec<SyncDayDetail> = Vec::with_capacity(detail_by_date.len());

        for date in all_dates {
            if let Some(day) = detail_by_date.get(&date) {
                let day_cats: Vec<(u16, u32)> = day
                    .categories
                    .iter()
                    .filter(|c| c.duration_ms > 0)
                    .map(|c| {
                        (
                            intern_cat(&c.category_id, &c.name, c.color_hex),
                            ms_to_sec(c.duration_ms),
                        )
                    })
                    .collect();

                let mut sync_blocks: Vec<SyncBlock> = Vec::with_capacity(day.blocks.len());
                for blk in &day.blocks {
                    if blk.active_ms <= 0 {
                        continue;
                    }
                    let dom_cat = intern_cat(
                        &blk.dominant_cat_id,
                        &blk.dominant_cat_name,
                        blk.dominant_color,
                    );
                    let blk_cats: Vec<(u16, u32)> = blk
                        .categories
                        .iter()
                        .filter(|c| c.duration_ms > 0)
                        .map(|c| {
                            (
                                intern_cat(&c.category_id, &c.name, c.color_hex),
                                ms_to_sec(c.duration_ms),
                            )
                        })
                        .collect();

                    let mut blk_apps: Vec<SyncBlockApp> = Vec::with_capacity(blk.apps.len().min(5));
                    for app in blk.apps.iter().take(5) {
                        if app.duration_ms <= 0 {
                            continue;
                        }
                        let app_cat =
                            intern_cat(&app.category_id, &app.category_name, app.category_color);
                        let app_idx = intern_app(
                            &app.exe_key,
                            &app.display_name,
                            app_cat,
                            app.is_browser,
                        );
                        if app_idx == SYNC_NONE_APP {
                            continue;
                        }
                        let doms: Vec<(String, u32)> = app
                            .domains
                            .iter()
                            .take(3)
                            .filter(|d| d.duration_ms > 0)
                            .map(|d| (d.domain.clone(), ms_to_sec(d.duration_ms)))
                            .collect();
                        let title = app
                            .primary_title
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| truncate_chars(s, 52));
                        blk_apps.push(SyncBlockApp {
                            app: app_idx,
                            sec: ms_to_sec(app.duration_ms),
                            doms,
                            title,
                        });
                    }

                    let s = blk.start_min.min(1440);
                    let e = blk.end_min.clamp(s, 1440);
                    let title = blk
                        .primary_title
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| truncate_chars(s, 52));
                    sync_blocks.push(SyncBlock {
                        s,
                        e,
                        cat: dom_cat,
                        sec: ms_to_sec(blk.active_ms),
                        cats: blk_cats,
                        apps: blk_apps,
                        title,
                    });
                }

                let sync_gaps: Vec<(u16, u16, u32)> = day
                    .away_gaps
                    .iter()
                    .map(|g| {
                        let gs = min_f_to_tenths(g.start_min_f);
                        let ge = min_f_to_tenths(g.end_min_f).max(gs);
                        (gs, ge, ms_to_sec(g.duration_ms))
                    })
                    .collect();

                // 预处理时刻：同主题相邻间隔 <= 2.0 分钟（且不跨越任何 away_gap）先合并
                struct PreMoment {
                    thread_key: String,
                    thread_name: String,
                    color_index: usize,
                    start_min_f: f32,
                    end_min_f: f32,
                    duration_ms: i64,
                    rep_dur_ms: i64,
                    title: String,
                    app_name: String,
                    exe_key: String,
                    domain: Option<String>,
                    category_id: String,
                    category_name: String,
                    category_color: u32,
                    session_count: usize,
                }

                let mut pre_moments: Vec<PreMoment> = Vec::with_capacity(day.moments.len());
                let mut last_by_thread: HashMap<String, usize> = HashMap::new();
                for m in &day.moments {
                    if m.duration_ms <= 0 {
                        continue;
                    }
                    let can_merge = last_by_thread.get(&m.thread_key).copied().filter(|&pi| {
                        let prev = &pre_moments[pi];
                        let gap = m.start_min_f - prev.end_min_f;
                        let crossed_away = day.away_gaps.iter().any(|g| {
                            g.end_min_f > prev.end_min_f && g.start_min_f < m.start_min_f
                        });
                        !crossed_away && (-0.25..=2.0).contains(&gap)
                    });
                    if let Some(pi) = can_merge {
                        let prev = &mut pre_moments[pi];
                        prev.end_min_f = prev.end_min_f.max(m.end_min_f);
                        prev.duration_ms += m.duration_ms;
                        prev.session_count = prev.session_count.saturating_add(m.session_count);
                        if m.duration_ms > prev.rep_dur_ms && !m.title.trim().is_empty() {
                            prev.rep_dur_ms = m.duration_ms;
                            prev.title = m.title.clone();
                            prev.app_name = m.app_name.clone();
                            prev.exe_key = m.exe_key.clone();
                            prev.category_id = m.category_id.clone();
                            prev.category_name = m.category_name.clone();
                            prev.category_color = m.category_color;
                        }
                    } else {
                        let idx = pre_moments.len();
                        last_by_thread.insert(m.thread_key.clone(), idx);
                        pre_moments.push(PreMoment {
                            thread_key: m.thread_key.clone(),
                            thread_name: m.thread_name.clone(),
                            color_index: m.color_index,
                            start_min_f: m.start_min_f,
                            end_min_f: m.end_min_f,
                            duration_ms: m.duration_ms,
                            rep_dur_ms: m.duration_ms,
                            title: m.title.clone(),
                            app_name: m.app_name.clone(),
                            exe_key: m.exe_key.clone(),
                            domain: m.domain.clone(),
                            category_id: m.category_id.clone(),
                            category_name: m.category_name.clone(),
                            category_color: m.category_color,
                            session_count: m.session_count.max(1),
                        });
                    }
                }

                // 仅当当日存在 >= 15s 正式时刻时过滤 < 15s 瞬时切换（稀疏日完整保留）
                if pre_moments.iter().any(|m| m.duration_ms >= 15_000) {
                    pre_moments.retain(|m| m.duration_ms >= 15_000);
                }

                // 单日超过 200 条时按时长保留 Top 200，再按时间顺序输出
                if pre_moments.len() > SCREEN_TIME_SYNC_MAX_MOMENTS_PER_DAY {
                    pre_moments.sort_by(|a, b| {
                        b.duration_ms
                            .cmp(&a.duration_ms)
                            .then_with(|| a.start_min_f.total_cmp(&b.start_min_f))
                            .then_with(|| a.thread_key.cmp(&b.thread_key))
                    });
                    pre_moments.truncate(SCREEN_TIME_SYNC_MAX_MOMENTS_PER_DAY);
                }
                pre_moments.sort_by(|a, b| {
                    a.start_min_f
                        .total_cmp(&b.start_min_f)
                        .then_with(|| a.thread_key.cmp(&b.thread_key))
                        .then_with(|| a.end_min_f.total_cmp(&b.end_min_f))
                });

                let thread_meta_by_key: HashMap<&str, &DayThreadSummary> =
                    day.threads.iter().map(|t| (t.key.as_str(), t)).collect();

                let mut sync_moments: Vec<SyncMoment> = Vec::with_capacity(pre_moments.len());
                for m in pre_moments {
                    let (th_cat_id, th_cat_name, th_cat_color, th_domain, th_color_idx, th_name) =
                        if let Some(tm) = thread_meta_by_key.get(m.thread_key.as_str()) {
                            (
                                tm.category_id.as_str(),
                                tm.category_name.as_str(),
                                tm.category_color,
                                tm.domain.clone(),
                                (tm.color_index % THREAD_PALETTE_LIGHT.len()) as u8,
                                tm.name.as_str(),
                            )
                        } else {
                            (
                                m.category_id.as_str(),
                                m.category_name.as_str(),
                                m.category_color,
                                m.domain.clone(),
                                (m.color_index % THREAD_PALETTE_LIGHT.len()) as u8,
                                m.thread_name.as_str(),
                            )
                        };
                    let th_cat = intern_cat(th_cat_id, th_cat_name, th_cat_color);
                    let Some(th_idx) = intern_thread(
                        &m.thread_key,
                        th_name,
                        th_cat,
                        th_color_idx,
                        th_domain,
                    ) else {
                        continue;
                    };

                    let app_idx = if !m.exe_key.is_empty() || !m.app_name.is_empty() {
                        let m_cat = intern_cat(&m.category_id, &m.category_name, m.category_color);
                        intern_app(
                            &m.exe_key,
                            &m.app_name,
                            m_cat,
                            is_browser_exe(&m.exe_key),
                        )
                    } else {
                        SYNC_NONE_APP
                    };

                    let s = min_f_to_tenths(m.start_min_f);
                    let e = min_f_to_tenths(m.end_min_f).max(s);
                    let trimmed_t = m.title.trim();
                    let t = if trimmed_t.is_empty() || trimmed_t.eq_ignore_ascii_case(th_name) {
                        None
                    } else {
                        Some(truncate_chars(trimmed_t, 52))
                    };
                    sync_moments.push(SyncMoment {
                        th: th_idx,
                        app: app_idx,
                        s,
                        e,
                        sec: ms_to_sec(m.duration_ms),
                        n: m.session_count.clamp(1, u16::MAX as usize) as u16,
                        t,
                    });
                }
                sync_moments.sort_by_key(|m| (m.s, m.th, m.e));

                let day_sec = ms_to_sec(day.total_active_ms);
                let first_m = day.first_active_min.map(|v| v.min(1440));
                let last_m = day
                    .last_active_min
                    .map(|v| v.min(1440).max(first_m.unwrap_or(0)));
                summaries.push(SyncDaySummary {
                    d: date,
                    sec: day_sec,
                    cats: day_cats.clone(),
                });
                days.push(SyncDayDetail {
                    d: date,
                    sec: day_sec,
                    first_m,
                    last_m,
                    cats: day_cats,
                    gaps: sync_gaps,
                    blocks: sync_blocks,
                    moments: sync_moments,
                });
            } else if let Some(sum) = summary_map.get(&date) {
                let sum_cats: Vec<(u16, u32)> = sum
                    .categories
                    .iter()
                    .filter(|c| c.duration_ms > 0)
                    .map(|c| {
                        (
                            intern_cat(&c.category_id, &c.name, c.color_hex),
                            ms_to_sec(c.duration_ms),
                        )
                    })
                    .collect();
                summaries.push(SyncDaySummary {
                    d: date,
                    sec: ms_to_sec(sum.total_active_ms),
                    cats: sum_cats,
                });
            }
        }

        let dev = if source_device.trim().is_empty() {
            "Day0-Desktop".to_string()
        } else {
            source_device.trim().to_string()
        };

        // 确定性导出时间戳：严格源自导出窗口内最新活跃会话结束时间（而非墙钟 Local::now），
        // 保证无新活动时 screen_time_checksum 100% 稳定，避免击穿 UpToDate / 服务端去重。
        let exported_at = self
            .query_latest_active_end_ms(summary_start, today)
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .map(|dt| dt.to_rfc3339())
            .or_else(|| {
                days.last().and_then(|d| {
                    let lm = d.last_m?;
                    let base = d.d.and_hms_opt(0, 0, 0)?.and_utc();
                    Some((base + Duration::minutes(i64::from(lm))).to_rfc3339())
                })
            })
            .unwrap_or_else(|| {
                let latest_date = summaries
                    .last()
                    .map(|s| s.d)
                    .or_else(|| days.last().map(|d| d.d))
                    .unwrap_or(today);
                format!("{}T00:00:00Z", latest_date.format("%Y-%m-%d"))
            });

        Ok(ScreenTimeSyncSnapshot {
            schema_version: SCREEN_TIME_SYNC_SCHEMA,
            exported_at,
            source_device: dev,
            categories,
            apps,
            threads,
            summaries,
            days,
        })
    }
}

/// 区间并集计算当日精确活跃时长（杜绝重叠会话双算）、起止时刻及 >=25m 可折叠离开段。
fn compute_union_stats_and_gaps(
    intervals: &mut [(i64, i64)],
    explicit_aways: &[(i64, i64)],
    day_start_ms: i64,
    day_end_ms: i64,
) -> (i64, Option<u16>, Option<u16>, Vec<AwayGap>) {
    if intervals.is_empty() {
        return (0, None, None, Vec::new());
    }
    intervals.sort_by_key(|&(s, e)| (s, e));
    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(intervals.len());
    for &(s, e) in intervals.iter() {
        if let Some(last) = merged.last_mut()
            && s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        merged.push((s, e));
    }

    let total_ms: i64 = merged.iter().map(|(s, e)| (e - s).max(0)).sum();
    let first_min = merged
        .first()
        .map(|&(s, _)| (ms_to_local_min_f(s, day_start_ms, day_end_ms).floor() as u16).min(1439));
    let last_min = merged
        .last()
        .map(|&(_, e)| (ms_to_local_min_f(e, day_start_ms, day_end_ms).ceil() as u16).min(1440));

    // 在合并后的活跃区间之间提取 >= 25 分钟的离开空白（与 SimpleTimelineView.tsx BREAK_GAP_MS 一致）
    let mut gaps: Vec<AwayGap> = Vec::new();
    for pair in merged.windows(2) {
        let g_start = pair[0].1;
        let g_end = pair[1].0;
        let dur = g_end - g_start;
        if dur >= FOLD_AWAY_MIN_MS {
            gaps.push(AwayGap {
                start_min_f: ms_to_local_min_f(g_start, day_start_ms, day_end_ms),
                end_min_f: ms_to_local_min_f(g_end, day_start_ms, day_end_ms),
                duration_ms: dur,
            });
        }
    }
    // 兼顾显式记录且落在区间内的较长 away 段（去重）
    for &(as_ms, ae_ms) in explicit_aways {
        if ae_ms - as_ms < FOLD_AWAY_MIN_MS {
            continue;
        }
        let s_f = ms_to_local_min_f(as_ms, day_start_ms, day_end_ms);
        let e_f = ms_to_local_min_f(ae_ms, day_start_ms, day_end_ms);
        let inside_active = merged.first().is_some_and(|f| as_ms >= f.0)
            && merged.last().is_some_and(|l| ae_ms <= l.1);
        let overlaps_existing = gaps.iter().any(|g| g.end_min_f > s_f && g.start_min_f < e_f);
        if inside_active && !overlaps_existing {
            gaps.push(AwayGap {
                start_min_f: s_f,
                end_min_f: e_f,
                duration_ms: ae_ms - as_ms,
            });
        }
    }
    gaps.sort_by(|a, b| a.start_min_f.total_cmp(&b.start_min_f));

    (total_ms, first_min, last_min, gaps)
}

fn ms_to_local_min_f(ts_ms: i64, day_start_ms: i64, day_end_ms: i64) -> f32 {
    if ts_ms <= day_start_ms {
        return 0.0;
    }
    if ts_ms >= day_end_ms {
        return 1440.0;
    }
    // 标准 24 小时无夏令时跳变日直接线性换算（零系统时区调用，精度完全等价）
    if day_end_ms - day_start_ms == 86_400_000 {
        return (((ts_ms - day_start_ms) as f64) / 60_000.0).clamp(0.0, 1440.0) as f32;
    }
    if let Some(dt) = Local.timestamp_millis_opt(ts_ms).earliest() {
        let mins = dt.hour() as f32 * 60.0
            + dt.minute() as f32
            + (dt.second() as f32 + dt.timestamp_subsec_millis() as f32 / 1000.0) / 60.0;
        return mins.clamp(0.0, 1440.0);
    }
    (((ts_ms - day_start_ms) as f64) / 60_000.0).clamp(0.0, 1440.0) as f32
}

pub fn normalize_bucket_mins(mins: u16) -> u16 {
    match mins {
        0..=7 => 5,
        8..=22 => 15,
        23..=45 => 30,
        _ => 60,
    }
}

/// 根据时间轴每小时像素密度自适应选择最舒适的屏幕时间聚合粒度（防低密度下卡片挤压重叠）。
pub fn adaptive_bucket_mins_for_hour_height(hour_height: f32) -> u16 {
    if hour_height < 44.0 {
        60
    } else if hour_height < 68.0 {
        30
    } else {
        15
    }
}

fn build_local_day_bounds(
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Vec<(NaiveDate, i64, i64)> {
    let mut day_bounds = Vec::new();
    let mut cur_day = start_date;
    let mut cur_start = local_day_start_ms(cur_day);
    while cur_day <= end_date {
        let next_day = cur_day + Duration::days(1);
        let next_start = local_day_start_ms(next_day);
        day_bounds.push((cur_day, cur_start, next_start));
        cur_day = next_day;
        cur_start = next_start;
    }
    day_bounds
}

/// DST 安全本地午夜时间戳：若某时区春季拨快跳过 00:00:00，自动向前步进至当日首个有效本地时刻（绝不回退 1970）。
fn local_day_start_ms(date: NaiveDate) -> i64 {
    for mins in 0..180u32 {
        let h = mins / 60;
        let m = mins % 60;
        if let Some(naive) = date.and_hms_opt(h, m, 0)
            && let Some(dt) = Local
                .from_local_datetime(&naive)
                .earliest()
                .or_else(|| Local.from_local_datetime(&naive).latest())
            {
                return dt.timestamp_millis();
            }
    }
    date.and_hms_opt(0, 0, 0)
        .map(|n| n.and_utc().timestamp_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_mock_clipflow_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("day0_st_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let db_path = dir.join("chenocr.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE sr_apps (
                 id INTEGER PRIMARY KEY,
                 exe_key TEXT NOT NULL,
                 display_name TEXT NOT NULL,
                 icon_rel_path TEXT,
                 default_stage TEXT NOT NULL DEFAULT 'browse'
             );
             CREATE TABLE sr_title_dict (
                 id INTEGER PRIMARY KEY,
                 app_id INTEGER NOT NULL,
                 raw_title TEXT NOT NULL,
                 subwindow_name TEXT NOT NULL,
                 domain TEXT,
                 git_repo TEXT
             );
             CREATE TABLE sr_sessions (
                 id INTEGER PRIMARY KEY,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL,
                 app_id INTEGER,
                 title_id INTEGER,
                 stage TEXT NOT NULL,
                 source TEXT NOT NULL DEFAULT 'auto',
                 manual_note TEXT
             );",
        )
        .unwrap();

        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let d0 = local_day_start_ms(day);

        conn.execute(
            "INSERT INTO sr_apps (id, exe_key, display_name, icon_rel_path, default_stage) VALUES
             (1, 'code.exe', 'VS Code', NULL, 'flow'),
             (2, 'tabbit browser.exe', 'Tabbit Browser', NULL, 'browse')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sr_title_dict (id, app_id, raw_title, subwindow_name, domain, git_repo) VALUES
             (1, 2, '动态首页-哔哩哔哩 - Tabbit', '动态首页-哔哩哔哩', NULL, NULL),
             (2, 2, '主页 / X - Tabbit', '主页 / X', 'x.com', NULL),
             (3, 1, '屏幕时间 - jtieban - Visual Studio Code', '屏幕时间 - jtieban', NULL, 'jtieban')",
            [],
        )
        .unwrap();

        // 10:00–10:30：VS Code 连续开发（中间 1m 切去 x.com）
        // 10:30–10:44：Tabbit Browser 刷 B 站（刻意设 domain=NULL，校验零迁移自动补推 bilibili.com -> 哔哩哔哩）
        // 11:00–12:00：away 离开段（>= 25m 应折叠）
        // 12:00–12:15：手动离线活动（source='manual', app_id=NULL）
        conn.execute(
            "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source, manual_note) VALUES
             (?1, ?2, 1, 3, 'flow', 'auto', NULL),
             (?3, ?4, 2, 2, 'distract', 'auto', NULL),
             (?5, ?6, 1, 3, 'flow', 'auto', NULL),
             (?7, ?8, 2, 1, 'distract', 'auto', NULL),
             (?9, ?10, NULL, NULL, 'away', 'away', NULL),
             (?11, ?12, NULL, NULL, 'create', 'manual', '午休读书')",
            params![
                d0 + 10 * 3_600_000,
                d0 + 10 * 3_600_000 + 14 * 60_000,
                d0 + 10 * 3_600_000 + 14 * 60_000,
                d0 + 10 * 3_600_000 + 15 * 60_000,
                d0 + 10 * 3_600_000 + 15 * 60_000,
                d0 + 10 * 3_600_000 + 30 * 60_000,
                d0 + 10 * 3_600_000 + 30 * 60_000,
                d0 + 10 * 3_600_000 + 44 * 60_000,
                d0 + 11 * 3_600_000,
                d0 + 12 * 3_600_000,
                d0 + 12 * 3_600_000,
                d0 + 12 * 3_600_000 + 15 * 60_000,
            ],
        )
        .unwrap();

        dir
    }

    #[test]
    fn buckets_threads_domain_healing_manual_and_away_gaps() {
        let dir = setup_mock_clipflow_dir("full_pipeline");
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();

        let mut reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        let days = reader.query_range_days(day, day, 15).unwrap();
        assert_eq!(days.len(), 1);
        let d = &days[0];

        // 14m + 1m + 15m + 14m + 15m(manual) = 59m（away 排除）
        assert_eq!(d.total_active_ms, 59 * 60_000);
        assert_eq!(d.first_active_min, Some(600));
        assert_eq!(d.last_active_min, Some(735));
        assert_eq!(d.away_gaps.len(), 1);
        assert!(d.away_gaps[0].duration_ms >= 60 * 60_000);

        // Hindsight 分桶：10:00–10:30 development, 10:30–10:45 video(自动补推 bilibili.com!), 12:00–12:15 manual(work)
        assert_eq!(d.blocks.len(), 3);
        assert_eq!(d.blocks[0].dominant_cat_id, "development");
        assert_eq!(d.blocks[1].dominant_cat_id, "video");
        assert_eq!(d.blocks[1].apps[0].domains[0].domain, "bilibili.com");
        assert_eq!(d.blocks[1].apps[0].domains[0].friendly_name, "哔哩哔哩");
        assert_eq!(d.blocks[2].apps[0].display_name, "午休读书");

        // 简洁版并行泳道线程应识别出 jtieban / 午休读书 / 哔哩哔哩 / X
        assert!(d.threads.iter().any(|t| t.name == "哔哩哔哩"));
        assert!(d.threads.iter().any(|t| t.name == "午休读书"));
        assert!(d.threads.iter().any(|t| t.name == "jtieban"));

        // 活跃日期与 SQL 日汇总一致
        let active_days = reader.query_active_days(day, day).unwrap();
        assert!(active_days.contains(&day));
        let summaries = reader.query_daily_summaries(day, day).unwrap();
        assert_eq!(summaries[&day].total_active_ms, 59 * 60_000);

        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sparse_day_and_overlapping_sessions_are_never_dropped_or_double_counted() {
        let dir = std::env::temp_dir().join(format!("day0_st_sparse_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open(dir.join("chenocr.db")).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE sr_apps (id INTEGER PRIMARY KEY, exe_key TEXT NOT NULL, display_name TEXT NOT NULL, icon_rel_path TEXT);
             CREATE TABLE sr_title_dict (id INTEGER PRIMARY KEY, app_id INTEGER NOT NULL, raw_title TEXT NOT NULL, subwindow_name TEXT NOT NULL, domain TEXT, git_repo TEXT);
             CREATE TABLE sr_sessions (id INTEGER PRIMARY KEY, start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, app_id INTEGER, title_id INTEGER, stage TEXT NOT NULL, source TEXT NOT NULL DEFAULT 'auto', manual_note TEXT);",
        ).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let d0 = local_day_start_ms(day);
        conn.execute("INSERT INTO sr_apps VALUES (1, 'code.exe', 'VS Code', NULL)", []).unwrap();
        // 两条完全重叠的 3 秒会话：并集为 3s（不是 6s），且稀疏日兜底仍输出 1 个可见块
        conn.execute(
            "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source) VALUES (?1, ?2, 1, NULL, 'flow', 'auto'), (?1, ?2, 1, NULL, 'flow', 'auto')",
            params![d0 + 23 * 3_600_000 + 50 * 60_000, d0 + 23 * 3_600_000 + 50 * 60_000 + 3_000],
        ).unwrap();

        let mut reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        let days = reader.query_range_days(day, day, 15).unwrap();
        assert_eq!(days[0].total_active_ms, 3_000);
        assert_eq!(days[0].blocks.len(), 1);
        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adaptive_bucket_mins_scales_with_hour_height() {
        assert_eq!(adaptive_bucket_mins_for_hour_height(32.0), 60);
        assert_eq!(adaptive_bucket_mins_for_hour_height(43.9), 60);
        assert_eq!(adaptive_bucket_mins_for_hour_height(44.0), 30);
        assert_eq!(adaptive_bucket_mins_for_hour_height(56.0), 30);
        assert_eq!(adaptive_bucket_mins_for_hour_height(62.0), 30);
        assert_eq!(adaptive_bucket_mins_for_hour_height(67.9), 30);
        assert_eq!(adaptive_bucket_mins_for_hour_height(68.0), 15);
        assert_eq!(adaptive_bucket_mins_for_hour_height(90.0), 15);
        assert_eq!(adaptive_bucket_mins_for_hour_height(112.0), 15);
    }

    #[test]
    fn classifier_priority_order_latest_active_date_and_shrink_memory() {
        let dir = setup_mock_clipflow_dir("clf_latest");
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();

        let reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        // latest_active_date 跳过 away 并命中索引友好查询
        assert_eq!(reader.latest_active_date(), Some(day));
        // 只读模式下 shrink_memory 不报错也不写入
        reader.shrink_memory();

        // 分类器优先级：domain > title > exe > exe_contains > stage fallback
        let clf = CategoryClassifier::builtin_default(AppLang::Zh);
        assert_eq!(
            clf.classify("chrome.exe", Some("gist.github.com"), "Rust", "browse").id,
            "development"
        );
        assert_eq!(
            clf.classify("chrome.exe", Some("www.bilibili.com"), "教程", "flow").id,
            "work"
        );
        assert_eq!(
            clf.classify("chrome.exe", Some("www.bilibili.com"), "娱乐", "distract").id,
            "video"
        );
        assert_eq!(
            clf.classify("CODE.EXE", None, "", "browse").id,
            "development"
        );
        assert_eq!(
            clf.classify("my-antigravity-dev.exe", None, "", "browse").id,
            "development"
        );
        assert_eq!(
            clf.classify("chrome.exe", None, "", "distract").id,
            "entertainment"
        );
        assert_eq!(
            clf.classify("chrome.exe", None, "", "browse").id,
            "browsing"
        );

        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_sync_snapshot_exports_compact_valid_data_without_icon_paths_and_caps_moments() {
        let dir = setup_mock_clipflow_dir("sync_snapshot");
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let older_day = day - Duration::days(45);
        let d_old = local_day_start_ms(older_day);
        let d_cur = local_day_start_ms(day);

        // 注入本机图标相对路径、45 天前历史会话（仅 summary，无 detail）以及超过 200 条独立时刻以验证 200 条上限
        {
            let conn = Connection::open(dir.join("chenocr.db")).unwrap();
            conn.execute(
                "UPDATE sr_apps SET icon_rel_path = 'icons/secret_local_icon.png' WHERE id = 1",
                [],
            )
            .unwrap();
            // 45 天前仅应出现在 summaries，不应出现在最近 30 天 days
            conn.execute(
                "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source, manual_note)
                 VALUES (?1, ?2, 1, 3, 'flow', 'auto', NULL)",
                params![d_old + 9 * 3_600_000, d_old + 10 * 3_600_000],
            )
            .unwrap();

            // 在 day+1 上插入 225 条间隔 4 分钟（> 2m 不预合并）且每条 30s（>= 15s 不被过滤）的时刻，验证上限 200 与时间升序
            let busy_day = day + Duration::days(1);
            let d_busy = local_day_start_ms(busy_day);
            let mut stmt = conn
                .prepare(
                    "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source, manual_note)
                     VALUES (?1, ?2, 1, 3, 'flow', 'auto', NULL)",
                )
                .unwrap();
            for i in 0..225i64 {
                let s = d_busy + i * 4 * 60_000;
                let dur = (20 + (i % 40)) * 1_000;
                stmt.execute(params![s, s + dur]).unwrap();
            }
            // 在 day 上额外加一条 12:20 的 8s 短切换（< 15s），应被 moments 过滤且不产生新离开空白
            conn.execute(
                "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source, manual_note)
                 VALUES (?1, ?2, 2, 2, 'distract', 'auto', NULL)",
                params![
                    d_cur + 12 * 3_600_000 + 20 * 60_000,
                    d_cur + 12 * 3_600_000 + 20 * 60_000 + 8_000
                ],
            )
            .unwrap();
        }

        let today = day + Duration::days(1);
        let mut reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        let snap = reader.build_sync_snapshot(today, "Desktop-Main").unwrap();

        crate::screen_time_sync::validate_sync_snapshot(&snap).expect("snapshot must validate");
        assert_eq!(snap.source_device, "Desktop-Main");
        // summaries 应覆盖 older_day、day、today 共 3 天；days 仅覆盖最近 30 天（day 与 today）
        assert_eq!(snap.summaries.len(), 3);
        assert_eq!(snap.days.len(), 2);
        assert!(snap.summaries.iter().any(|s| s.d == older_day && s.sec == 3600));
        assert!(!snap.days.iter().any(|d| d.d == older_day));

        // 验证 summaries 与 detail 对最近 30 天完全一致
        let detail_day = snap.days.iter().find(|d| d.d == day).unwrap();
        let sum_day = snap.summaries.iter().find(|s| s.d == day).unwrap();
        assert_eq!(detail_day.sec, sum_day.sec);
        assert_eq!(detail_day.cats, sum_day.cats);
        assert_eq!(detail_day.gaps.len(), 1);
        // 8s 瞬时切换（12:20 = 7400 tenths）已被过滤
        assert!(!detail_day.moments.iter().any(|m| m.s >= 7400));

        // 验证 225 条时刻被裁剪为 200 条且严格保持时间升序
        let busy_detail = snap.days.iter().find(|d| d.d == today).unwrap();
        assert_eq!(busy_detail.moments.len(), SCREEN_TIME_SYNC_MAX_MOMENTS_PER_DAY);
        for w in busy_detail.moments.windows(2) {
            assert!(w[0].s <= w[1].s, "moments must remain chronological");
        }

        // 验证序列化 JSON 零本机路径泄漏且体积极紧凑
        let json = serde_json::to_string(&snap).unwrap();
        assert!(!json.contains("secret_local_icon.png"));
        assert!(!json.contains("icon_path"));
        assert!(json.len() < 32_000, "unexpectedly large json: {}", json.len());

        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_sync_snapshot_exported_at_and_checksum_are_deterministic_until_new_session() {
        let dir = setup_mock_clipflow_dir("sync_deterministic");
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let d0 = local_day_start_ms(day);

        let mut reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        let snap1 = reader.build_sync_snapshot(day, "Desktop-Det").unwrap();
        let cs1 = crate::backup::compute_screen_time_checksum(&snap1).unwrap();

        // 跨越墙钟秒边界后再次导出，exported_at 与 checksum 必须完全一致
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let snap2 = reader.build_sync_snapshot(day, "Desktop-Det").unwrap();
        let cs2 = crate::backup::compute_screen_time_checksum(&snap2).unwrap();
        assert_eq!(snap1.exported_at, snap2.exported_at);
        assert_eq!(cs1, cs2);
        assert!(DateTime::parse_from_rfc3339(&snap1.exported_at).is_ok());

        // 新增一条更晚的活跃会话后，exported_at 与 checksum 均必须同步变更
        {
            let conn = Connection::open(dir.join("chenocr.db")).unwrap();
            conn.execute(
                "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source, manual_note)
                 VALUES (?1, ?2, 1, 3, 'flow', 'auto', NULL)",
                params![
                    d0 + 15 * 3_600_000,
                    d0 + 15 * 3_600_000 + 20 * 60_000,
                ],
            )
            .unwrap();
        }
        let snap3 = reader.build_sync_snapshot(day, "Desktop-Det").unwrap();
        let cs3 = crate::backup::compute_screen_time_checksum(&snap3).unwrap();
        assert_ne!(snap1.exported_at, snap3.exported_at);
        assert_ne!(cs1, cs3);
        let t1 = DateTime::parse_from_rfc3339(&snap1.exported_at).unwrap();
        let t3 = DateTime::parse_from_rfc3339(&snap3.exported_at).unwrap();
        assert!(t3 > t1);

        // 空窗口回落到确定性 UTC 午夜时间戳
        let empty_day = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
        let snap_empty = reader.build_sync_snapshot(empty_day, "Desktop-Det").unwrap();
        assert_eq!(snap_empty.exported_at, "2020-01-01T00:00:00Z");

        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn midnight_crossing_session_splits_daily_summaries_and_marks_both_active_days() {
        let dir = std::env::temp_dir().join(format!("day0_st_midnight_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open(dir.join("chenocr.db")).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE sr_apps (id INTEGER PRIMARY KEY, exe_key TEXT NOT NULL, display_name TEXT NOT NULL, icon_rel_path TEXT);
             CREATE TABLE sr_title_dict (id INTEGER PRIMARY KEY, app_id INTEGER NOT NULL, raw_title TEXT NOT NULL, subwindow_name TEXT NOT NULL, domain TEXT, git_repo TEXT);
             CREATE TABLE sr_sessions (id INTEGER PRIMARY KEY, start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, app_id INTEGER, title_id INTEGER, stage TEXT NOT NULL, source TEXT NOT NULL DEFAULT 'auto', manual_note TEXT);",
        )
        .unwrap();

        let day1 = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let day2 = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let d1_start = local_day_start_ms(day1);
        let d2_start = local_day_start_ms(day2);
        conn.execute("INSERT INTO sr_apps VALUES (1, 'code.exe', 'VS Code', NULL)", [])
            .unwrap();
        // 23:00 on day1 -> 02:00 on day2 (1h on day1, 2h on day2)
        conn.execute(
            "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source)
             VALUES (?1, ?2, 1, NULL, 'flow', 'auto')",
            params![d1_start + 23 * 3_600_000, d2_start + 2 * 3_600_000],
        )
        .unwrap();

        let reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();

        // Full 2-day query: both days active, 1h on day1 and 2h on day2
        let active_both = reader.query_active_days(day1, day2).unwrap();
        assert!(active_both.contains(&day1));
        assert!(active_both.contains(&day2));

        // Querying ONLY day2 must still detect day2 as active and report 2h
        let active_d2 = reader.query_active_days(day2, day2).unwrap();
        assert!(active_d2.contains(&day2));
        assert_eq!(active_d2.len(), 1);

        let sums_both = reader.query_daily_summaries(day1, day2).unwrap();
        assert_eq!(sums_both[&day1].total_active_ms, 3_600_000);
        assert_eq!(sums_both[&day2].total_active_ms, 2 * 3_600_000);

        let sums_d2 = reader.query_daily_summaries(day2, day2).unwrap();
        assert_eq!(sums_d2[&day2].total_active_ms, 2 * 3_600_000);

        drop(reader);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
