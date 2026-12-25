//! 跨端屏幕时间同步 DTO、校验、无损词典合并与移动端视图重建引擎（纯内存、零外部依赖、零本机路径泄漏）。

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{AppLang, CalendarColor};
use crate::screen_time::{friendly_site_name, is_browser_exe, truncate_chars};

pub const SCREEN_TIME_SYNC_SCHEMA: u32 = 1;
pub const SCREEN_TIME_SYNC_DETAIL_DAYS: usize = 30;
pub const SCREEN_TIME_SYNC_SUMMARY_DAYS: usize = 365;
pub const SCREEN_TIME_SYNC_MAX_MOMENTS_PER_DAY: usize = 200;
pub const SYNC_NONE_APP: u16 = u16::MAX;

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_none_app() -> u16 {
    SYNC_NONE_APP
}

fn is_none_app(v: &u16) -> bool {
    *v == SYNC_NONE_APP
}

fn default_one_u16() -> u16 {
    1
}

fn is_one_u16(v: &u16) -> bool {
    *v == 1
}

fn default_sync_schema() -> u32 {
    SCREEN_TIME_SYNC_SCHEMA
}

// ───────────────────────── 紧凑词典驻留同步 DTO（零 HashMap，100% 确定性 JSON） ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCategoryEntry {
    pub id: String,
    pub name: String,
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncAppEntry {
    pub exe: String,
    pub name: String,
    pub cat: u16,
    #[serde(default, skip_serializing_if = "is_false")]
    pub browser: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncThreadEntry {
    pub key: String,
    pub name: String,
    pub cat: u16,
    pub color_idx: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDaySummary {
    pub d: NaiveDate,
    pub sec: u32,
    pub cats: Vec<(u16, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBlockApp {
    pub app: u16,
    pub sec: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doms: Vec<(String, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBlock {
    pub s: u16,
    pub e: u16,
    pub cat: u16,
    pub sec: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cats: Vec<(u16, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<SyncBlockApp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// 精确活跃时刻（`s` / `e` 为 0.1 分钟整型单位，范围 `0..=14400`，对应 `0.0..=1440.0` 分钟）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMoment {
    pub th: u16,
    #[serde(default = "default_none_app", skip_serializing_if = "is_none_app")]
    pub app: u16,
    pub s: u16,
    pub e: u16,
    pub sec: u32,
    #[serde(default = "default_one_u16", skip_serializing_if = "is_one_u16")]
    pub n: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDayDetail {
    pub d: NaiveDate,
    pub sec: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_m: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_m: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cats: Vec<(u16, u32)>,
    /// 离开空白段 `(start_tenths, end_tenths, duration_sec)`。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<(u16, u16, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<SyncBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moments: Vec<SyncMoment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenTimeSyncSnapshot {
    #[serde(default = "default_sync_schema")]
    pub schema_version: u32,
    pub exported_at: String,
    pub source_device: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<SyncCategoryEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<SyncAppEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<SyncThreadEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<SyncDaySummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<SyncDayDetail>,
}

// ───────────────────────── 存储与 FFI 视图模型 ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredScreenTimeMeta {
    pub schema_version: u32,
    pub exported_at: String,
    pub source_device: String,
    pub checksum: String,
    pub categories: Vec<SyncCategoryEntry>,
    pub apps: Vec<SyncAppEntry>,
    pub threads: Vec<SyncThreadEntry>,
    pub total_days: usize,
    pub detail_days: usize,
    pub earliest_date: Option<NaiveDate>,
    pub latest_date: Option<NaiveDate>,
    pub latest_detail_date: Option<NaiveDate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredScreenTimeDay {
    pub date: NaiveDate,
    pub total_sec: u32,
    pub first_min: Option<u16>,
    pub last_min: Option<u16>,
    pub categories: Vec<(u16, u32)>,
    pub blocks: Vec<SyncBlock>,
    pub moments: Vec<SyncMoment>,
    pub away_gaps: Vec<(u16, u16, u32)>,
    pub has_detail: bool,
    pub source_exported_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StCategoryShareView {
    pub id: String,
    pub name: String,
    pub color_hex: u32,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StDomainUsageView {
    pub domain: String,
    pub friendly_name: String,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StAppUsageView {
    pub exe_key: String,
    pub display_name: String,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
    pub duration_ms: i64,
    pub is_browser: bool,
    pub domains: Vec<StDomainUsageView>,
    pub primary_title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StBlockView {
    pub date: NaiveDate,
    pub start_min: u16,
    pub end_min: u16,
    pub dominant_cat_id: String,
    pub dominant_cat_name: String,
    pub dominant_color: u32,
    pub active_ms: i64,
    pub primary_title: Option<String>,
    pub suggested_color: CalendarColor,
    pub suggested_title: String,
    pub categories: Vec<StCategoryShareView>,
    pub apps: Vec<StAppUsageView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StThreadSummaryView {
    pub key: String,
    pub name: String,
    pub color_index: u8,
    pub domain: Option<String>,
    pub duration_ms: i64,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StLaneBlockView {
    pub thread_key: String,
    pub thread_name: String,
    pub color_index: u8,
    pub start_min_f: f32,
    pub end_min_f: f32,
    pub active_ms: i64,
    pub title: String,
    pub app_name: String,
    pub exe_key: String,
    pub domain: Option<String>,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
    pub session_count: u16,
    pub is_rest: bool,
    pub suggested_color: CalendarColor,
    pub suggested_title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StAwayGapView {
    pub start_min_f: f32,
    pub end_min_f: f32,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StDayView {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub first_active_min: Option<u16>,
    pub last_active_min: Option<u16>,
    pub has_detail: bool,
    pub categories: Vec<StCategoryShareView>,
    pub threads: Vec<StThreadSummaryView>,
    pub lanes: Vec<Vec<StLaneBlockView>>,
    pub away_gaps: Vec<StAwayGapView>,
    pub blocks: Vec<StBlockView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StDaySummaryView {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub dominant_color: Option<u32>,
    pub categories: Vec<StCategoryShareView>,
}

// ───────────────────────── 完整性校验 ─────────────────────────

/// 校验同步快照的版本号、全部词典下标引用及时间范围（拒绝任何越界索引或非法时间段）。
pub fn validate_sync_snapshot(st: &ScreenTimeSyncSnapshot) -> Result<(), String> {
    if st.schema_version == 0 || st.schema_version > SCREEN_TIME_SYNC_SCHEMA {
        return Err(format!(
            "不支持的屏幕时间同步版本：v{}",
            st.schema_version
        ));
    }

    let cat_len = st.categories.len();
    let app_len = st.apps.len();
    let th_len = st.threads.len();

    if cat_len > u16::MAX as usize {
        return Err(format!("分类词典数量超限：{cat_len}"));
    }
    if app_len > SYNC_NONE_APP as usize {
        return Err(format!("应用词典数量超限：{app_len}"));
    }
    if th_len > u16::MAX as usize {
        return Err(format!("主题词典数量超限：{th_len}"));
    }

    for (i, app) in st.apps.iter().enumerate() {
        if (app.cat as usize) >= cat_len {
            return Err(format!(
                "apps[{i}] 引用了越界分类下标 {}（共 {cat_len} 项）",
                app.cat
            ));
        }
    }

    for (i, th) in st.threads.iter().enumerate() {
        if (th.cat as usize) >= cat_len {
            return Err(format!(
                "threads[{i}] 引用了越界分类下标 {}（共 {cat_len} 项）",
                th.cat
            ));
        }
    }

    for sum in &st.summaries {
        for &(cat, _) in &sum.cats {
            if (cat as usize) >= cat_len {
                return Err(format!(
                    "summary {} 引用了越界分类下标 {}（共 {cat_len} 项）",
                    sum.d, cat
                ));
            }
        }
    }

    for day in &st.days {
        if let Some(fm) = day.first_m
            && fm > 1440 {
                return Err(format!("day {} 的 first_m={} 超出 0..=1440", day.d, fm));
            }
        if let Some(lm) = day.last_m
            && lm > 1440 {
                return Err(format!("day {} 的 last_m={} 超出 0..=1440", day.d, lm));
            }
        if let (Some(fm), Some(lm)) = (day.first_m, day.last_m)
            && lm < fm {
                return Err(format!(
                    "day {} 的活跃时间范围非法（first_m={} > last_m={}）",
                    day.d, fm, lm
                ));
            }
        for &(cat, _) in &day.cats {
            if (cat as usize) >= cat_len {
                return Err(format!(
                    "day {} 引用了越界分类下标 {}（共 {cat_len} 项）",
                    day.d, cat
                ));
            }
        }
        for (gi, &(gs, ge, _)) in day.gaps.iter().enumerate() {
            if gs > 14400 || ge > 14400 || ge < gs {
                return Err(format!(
                    "day {} gaps[{gi}] 时间范围非法（{gs}..{ge}）",
                    day.d
                ));
            }
        }
        for (bi, blk) in day.blocks.iter().enumerate() {
            if blk.s > 1440 || blk.e > 1440 || blk.e < blk.s {
                return Err(format!(
                    "day {} blocks[{bi}] 分钟范围非法（{}..{}）",
                    day.d, blk.s, blk.e
                ));
            }
            if (blk.cat as usize) >= cat_len {
                return Err(format!(
                    "day {} blocks[{bi}] 引用了越界主导分类下标 {}",
                    day.d, blk.cat
                ));
            }
            for &(cat, _) in &blk.cats {
                if (cat as usize) >= cat_len {
                    return Err(format!(
                        "day {} blocks[{bi}] 引用了越界分类下标 {}",
                        day.d, cat
                    ));
                }
            }
            for (ai, ba) in blk.apps.iter().enumerate() {
                if ba.app == SYNC_NONE_APP || (ba.app as usize) >= app_len {
                    return Err(format!(
                        "day {} blocks[{bi}].apps[{ai}] 引用了越界应用下标 {}（共 {app_len} 项）",
                        day.d, ba.app
                    ));
                }
            }
        }
        for (mi, m) in day.moments.iter().enumerate() {
            if (m.th as usize) >= th_len {
                return Err(format!(
                    "day {} moments[{mi}] 引用了越界主题下标 {}（共 {th_len} 项）",
                    day.d, m.th
                ));
            }
            if m.app != SYNC_NONE_APP && (m.app as usize) >= app_len {
                return Err(format!(
                    "day {} moments[{mi}] 引用了越界应用下标 {}（共 {app_len} 项）",
                    day.d, m.app
                ));
            }
            if m.s > 14400 || m.e > 14400 || m.e < m.s {
                return Err(format!(
                    "day {} moments[{mi}] 时间范围非法（{}..{}）",
                    day.d, m.s, m.e
                ));
            }
        }
    }

    Ok(())
}

// ───────────────────────── 无损词典统一与双快照合并 ─────────────────────────

fn incoming_is_newer_or_tie(existing_at: &str, incoming_at: &str) -> bool {
    match (
        DateTime::parse_from_rfc3339(existing_at.trim()),
        DateTime::parse_from_rfc3339(incoming_at.trim()),
    ) {
        (Ok(e), Ok(i)) => i >= e,
        _ => true,
    }
}

fn remap_cat_shares(cats: &[(u16, u32)], cat_map: &[u16]) -> Vec<(u16, u32)> {
    let mut acc: BTreeMap<u16, u32> = BTreeMap::new();
    for &(c, sec) in cats {
        let Some(&mapped) = cat_map.get(c as usize) else {
            continue;
        };
        let entry = acc.entry(mapped).or_insert(0);
        *entry = entry.saturating_add(sec);
    }
    let mut out: Vec<(u16, u32)> = acc.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

fn remap_summary(sum: &SyncDaySummary, cat_map: &[u16]) -> SyncDaySummary {
    SyncDaySummary {
        d: sum.d,
        sec: sum.sec,
        cats: remap_cat_shares(&sum.cats, cat_map),
    }
}

fn remap_detail(
    day: &SyncDayDetail,
    cat_map: &[u16],
    app_map: &[u16],
    th_map: &[Option<u16>],
) -> SyncDayDetail {
    let blocks = day
        .blocks
        .iter()
        .map(|blk| SyncBlock {
            s: blk.s,
            e: blk.e,
            cat: cat_map.get(blk.cat as usize).copied().unwrap_or(0),
            sec: blk.sec,
            cats: remap_cat_shares(&blk.cats, cat_map),
            apps: blk
                .apps
                .iter()
                .filter_map(|ba| {
                    let mapped_app = app_map.get(ba.app as usize).copied()?;
                    if mapped_app == SYNC_NONE_APP {
                        return None;
                    }
                    Some(SyncBlockApp {
                        app: mapped_app,
                        sec: ba.sec,
                        doms: ba.doms.clone(),
                        title: ba.title.clone(),
                    })
                })
                .collect(),
            title: blk.title.clone(),
        })
        .collect();

    let mut moments: Vec<SyncMoment> = day
        .moments
        .iter()
        .filter_map(|m| {
            let mapped_th = th_map.get(m.th as usize).copied().flatten()?;
            let mapped_app = if m.app == SYNC_NONE_APP {
                SYNC_NONE_APP
            } else {
                app_map
                    .get(m.app as usize)
                    .copied()
                    .unwrap_or(SYNC_NONE_APP)
            };
            Some(SyncMoment {
                th: mapped_th,
                app: mapped_app,
                s: m.s,
                e: m.e,
                sec: m.sec,
                n: m.n,
                t: m.t.clone(),
            })
        })
        .collect();
    moments.sort_by_key(|m| (m.s, m.th, m.e));

    SyncDayDetail {
        d: day.d,
        sec: day.sec,
        first_m: day.first_m,
        last_m: day.last_m,
        cats: remap_cat_shares(&day.cats, cat_map),
        gaps: day.gaps.clone(),
        blocks,
        moments,
    }
}

/// 合并两份可能具有完全不同词典顺序的屏幕时间同步快照（用于 `RestoreMode::Merge`，零词典索引错位）。
pub fn merge_screen_time_snapshots(
    existing: &ScreenTimeSyncSnapshot,
    incoming: &ScreenTimeSyncSnapshot,
) -> ScreenTimeSyncSnapshot {
    let incoming_wins = incoming_is_newer_or_tie(&existing.exported_at, &incoming.exported_at);

    // 1. 统一分类词典（按 id 去重；容量上限 u16::MAX = 65535，索引 0..65535，溢出安全回落至 0）
    let mut categories: Vec<SyncCategoryEntry> = Vec::new();
    let mut cat_lookup: BTreeMap<String, u16> = BTreeMap::new();
    let mut existing_cat_map: Vec<u16> = Vec::with_capacity(existing.categories.len());
    for c in &existing.categories {
        let idx = if let Some(&u) = cat_lookup.get(&c.id) {
            u
        } else if categories.len() < u16::MAX as usize {
            let u = categories.len() as u16;
            categories.push(c.clone());
            cat_lookup.insert(c.id.clone(), u);
            u
        } else {
            0
        };
        existing_cat_map.push(idx);
    }
    let mut incoming_cat_map: Vec<u16> = Vec::with_capacity(incoming.categories.len());
    for c in &incoming.categories {
        let idx = if let Some(&u) = cat_lookup.get(&c.id) {
            if incoming_wins {
                categories[u as usize].name = c.name.clone();
                categories[u as usize].color = c.color;
            }
            u
        } else if categories.len() < u16::MAX as usize {
            let u = categories.len() as u16;
            categories.push(c.clone());
            cat_lookup.insert(c.id.clone(), u);
            u
        } else {
            0
        };
        incoming_cat_map.push(idx);
    }

    // 2. 统一应用词典（按 (exe.to_ascii_lowercase(), name) 去重；容量上限 SYNC_NONE_APP = 65535，索引 0..=65534，绝不分配 SYNC_NONE_APP）
    let mut apps: Vec<SyncAppEntry> = Vec::new();
    let mut app_lookup: BTreeMap<(String, String), u16> = BTreeMap::new();
    let mut existing_app_map: Vec<u16> = Vec::with_capacity(existing.apps.len());
    for a in &existing.apps {
        let key = (a.exe.to_ascii_lowercase(), a.name.clone());
        let remapped_cat = existing_cat_map.get(a.cat as usize).copied().unwrap_or(0);
        let idx = if let Some(&u) = app_lookup.get(&key) {
            u
        } else if apps.len() < SYNC_NONE_APP as usize {
            let u = apps.len() as u16;
            apps.push(SyncAppEntry {
                exe: a.exe.clone(),
                name: a.name.clone(),
                cat: remapped_cat,
                browser: a.browser,
            });
            app_lookup.insert(key, u);
            u
        } else {
            SYNC_NONE_APP
        };
        existing_app_map.push(idx);
    }
    let mut incoming_app_map: Vec<u16> = Vec::with_capacity(incoming.apps.len());
    for a in &incoming.apps {
        let key = (a.exe.to_ascii_lowercase(), a.name.clone());
        let remapped_cat = incoming_cat_map.get(a.cat as usize).copied().unwrap_or(0);
        let idx = if let Some(&u) = app_lookup.get(&key) {
            if incoming_wins {
                apps[u as usize].exe = a.exe.clone();
                apps[u as usize].cat = remapped_cat;
                apps[u as usize].browser = a.browser;
            }
            u
        } else if apps.len() < SYNC_NONE_APP as usize {
            let u = apps.len() as u16;
            apps.push(SyncAppEntry {
                exe: a.exe.clone(),
                name: a.name.clone(),
                cat: remapped_cat,
                browser: a.browser,
            });
            app_lookup.insert(key, u);
            u
        } else {
            SYNC_NONE_APP
        };
        incoming_app_map.push(idx);
    }

    // 3. 统一主题词典（按 key 去重；容量上限 u16::MAX = 65535，溢出返回 None 并在 remap_detail 中跳过关联时刻）
    let mut threads: Vec<SyncThreadEntry> = Vec::new();
    let mut th_lookup: BTreeMap<String, u16> = BTreeMap::new();
    let mut existing_th_map: Vec<Option<u16>> = Vec::with_capacity(existing.threads.len());
    for t in &existing.threads {
        let remapped_cat = existing_cat_map.get(t.cat as usize).copied().unwrap_or(0);
        let idx = if let Some(&u) = th_lookup.get(&t.key) {
            Some(u)
        } else if threads.len() < u16::MAX as usize {
            let u = threads.len() as u16;
            threads.push(SyncThreadEntry {
                key: t.key.clone(),
                name: t.name.clone(),
                cat: remapped_cat,
                color_idx: t.color_idx,
                domain: t.domain.clone(),
            });
            th_lookup.insert(t.key.clone(), u);
            Some(u)
        } else {
            None
        };
        existing_th_map.push(idx);
    }
    let mut incoming_th_map: Vec<Option<u16>> = Vec::with_capacity(incoming.threads.len());
    for t in &incoming.threads {
        let remapped_cat = incoming_cat_map.get(t.cat as usize).copied().unwrap_or(0);
        let idx = if let Some(&u) = th_lookup.get(&t.key) {
            if incoming_wins {
                let target = &mut threads[u as usize];
                target.name = t.name.clone();
                target.cat = remapped_cat;
                target.color_idx = t.color_idx;
                if t.domain.is_some() {
                    target.domain = t.domain.clone();
                }
            }
            Some(u)
        } else if threads.len() < u16::MAX as usize {
            let u = threads.len() as u16;
            threads.push(SyncThreadEntry {
                key: t.key.clone(),
                name: t.name.clone(),
                cat: remapped_cat,
                color_idx: t.color_idx,
                domain: t.domain.clone(),
            });
            th_lookup.insert(t.key.clone(), u);
            Some(u)
        } else {
            None
        };
        incoming_th_map.push(idx);
    }

    // 4. 按日期合并 summaries（newer wins，平局/不可解析时 incoming 优先；同时记录是否来自胜出侧）
    let mut summaries_map: BTreeMap<NaiveDate, (SyncDaySummary, bool)> = BTreeMap::new();
    for s in &existing.summaries {
        summaries_map.insert(s.d, (remap_summary(s, &existing_cat_map), !incoming_wins));
    }
    for s in &incoming.summaries {
        if !summaries_map.contains_key(&s.d) || incoming_wins {
            summaries_map.insert(s.d, (remap_summary(s, &incoming_cat_map), incoming_wins));
        }
    }

    // 5. 按日期合并 days（summary-only incoming 绝不擦除 existing 详情；同时记录是否来自胜出侧）
    let mut days_map: BTreeMap<NaiveDate, (SyncDayDetail, bool)> = BTreeMap::new();
    for d in &existing.days {
        days_map.insert(
            d.d,
            (
                remap_detail(d, &existing_cat_map, &existing_app_map, &existing_th_map),
                !incoming_wins,
            ),
        );
    }
    for d in &incoming.days {
        if !days_map.contains_key(&d.d) || incoming_wins {
            days_map.insert(
                d.d,
                (
                    remap_detail(d, &incoming_cat_map, &incoming_app_map, &incoming_th_map),
                    incoming_wins,
                ),
            );
        }
    }

    // 6. 对齐同日 summaries 与 days 的 sec/cats，确保单表持久化至 SQLite 后往返校验和 100% 一致
    for (&date, (detail, detail_from_winner)) in &mut days_map {
        match summaries_map.get_mut(&date) {
            Some((summary, summary_from_winner)) => {
                if *summary_from_winner && !*detail_from_winner {
                    detail.sec = summary.sec;
                    detail.cats = summary.cats.clone();
                } else {
                    summary.sec = detail.sec;
                    summary.cats = detail.cats.clone();
                }
            }
            None => {
                summaries_map.insert(
                    date,
                    (
                        SyncDaySummary {
                            d: date,
                            sec: detail.sec,
                            cats: detail.cats.clone(),
                        },
                        *detail_from_winner,
                    ),
                );
            }
        }
    }

    let (exported_at, source_device) = if incoming_wins {
        (incoming.exported_at.clone(), incoming.source_device.clone())
    } else {
        (existing.exported_at.clone(), existing.source_device.clone())
    };

    ScreenTimeSyncSnapshot {
        schema_version: SCREEN_TIME_SYNC_SCHEMA,
        exported_at,
        source_device,
        categories,
        apps,
        threads,
        summaries: summaries_map.into_values().map(|(s, _)| s).collect(),
        days: days_map.into_values().map(|(d, _)| d).collect(),
    }
}

// ───────────────────────── 本地化、配色映射与移动端视图重建 ─────────────────────────

pub fn localize_category_name(id: &str, fallback_name: &str, lang: AppLang) -> String {
    let localized = match (lang, id) {
        (AppLang::Zh, "development" | "flow") => Some("开发编程"),
        (AppLang::Zh, "ai") => Some("AI 助手"),
        (AppLang::Zh, "design") => Some("设计与创作"),
        (AppLang::Zh, "office") => Some("办公与笔记"),
        (AppLang::Zh, "communication") => Some("沟通协作"),
        (AppLang::Zh, "video_creation") => Some("剪辑与录屏"),
        (AppLang::Zh, "work" | "create") => Some("工作"),
        (AppLang::Zh, "browsing" | "browse") => Some("网页浏览"),
        (AppLang::Zh, "entertainment" | "distract") => Some("娱乐休闲"),
        (AppLang::Zh, "video") => Some("影音视频"),
        (AppLang::Zh, "music") => Some("音乐音频"),
        (AppLang::Zh, "games") => Some("游戏"),
        (AppLang::Zh, "files") => Some("文件与传输"),
        (AppLang::Zh, "system") => Some("系统工具"),
        (AppLang::Zh, "utilities") => Some("效率与系统"),
        (AppLang::Ja, "development" | "flow") => Some("開発"),
        (AppLang::Ja, "ai") => Some("AI"),
        (AppLang::Ja, "design") => Some("デザイン"),
        (AppLang::Ja, "office") => Some("オフィス"),
        (AppLang::Ja, "communication") => Some("連絡"),
        (AppLang::Ja, "video_creation") => Some("動画制作"),
        (AppLang::Ja, "work" | "create") => Some("仕事"),
        (AppLang::Ja, "browsing" | "browse") => Some("ブラウジング"),
        (AppLang::Ja, "entertainment" | "distract") => Some("娯楽"),
        (AppLang::Ja, "video") => Some("動画"),
        (AppLang::Ja, "music") => Some("音楽"),
        (AppLang::Ja, "games") => Some("ゲーム"),
        (AppLang::Ja, "files") => Some("ファイル"),
        (AppLang::Ja, "system") => Some("システム"),
        (AppLang::Ja, "utilities") => Some("ツール"),
        _ => None,
    };
    if let Some(name) = localized {
        return name.to_string();
    }
    let fb = fallback_name.trim();
    if !fb.is_empty() {
        fb.to_string()
    } else {
        id.to_string()
    }
}

pub fn suggested_calendar_color_for_cat(cat_id: &str) -> CalendarColor {
    match cat_id {
        "development" | "work" | "browsing" | "flow" | "browse" => CalendarColor::Sky,
        "office" | "communication" | "create" => CalendarColor::Mint,
        "design" | "ai" | "video_creation" => CalendarColor::Lavender,
        "entertainment" | "video" | "music" | "distract" => CalendarColor::Amber,
        "games" => CalendarColor::Coral,
        _ => CalendarColor::Slate,
    }
}

/// 生成简洁干净的「转为日程」建议标题（零 `' · '` 拼接）。
pub fn build_suggested_event_title(
    cat_name: &str,
    primary_title: Option<&str>,
    top_app: Option<(&str, bool, Option<&str>)>,
) -> String {
    if let Some(title) = primary_title.map(str::trim).filter(|s| !s.is_empty()) {
        return truncate_chars(title, 36);
    }
    if let Some((app_name, is_browser, top_domain)) = top_app {
        if is_browser
            && let Some(dom) = top_domain.map(str::trim).filter(|s| !s.is_empty()) {
                return friendly_site_name(dom);
            }
        let trimmed = app_name.trim();
        if !trimmed.is_empty() {
            return truncate_chars(trimmed, 36);
        }
    }
    cat_name.trim().to_string()
}

fn resolve_cat(meta: &StoredScreenTimeMeta, cat_idx: u16, lang: AppLang) -> (String, String, u32) {
    if let Some(c) = meta.categories.get(cat_idx as usize) {
        (
            c.id.clone(),
            localize_category_name(&c.id, &c.name, lang),
            c.color,
        )
    } else {
        (
            "utilities".to_string(),
            localize_category_name("utilities", "效率与系统", lang),
            0x8B93A3,
        )
    }
}

fn build_cat_share_views(
    meta: &StoredScreenTimeMeta,
    cats: &[(u16, u32)],
    lang: AppLang,
) -> Vec<StCategoryShareView> {
    let mut acc: BTreeMap<String, (String, u32, i64)> = BTreeMap::new();
    for &(cat_idx, sec) in cats {
        if sec == 0 {
            continue;
        }
        let (id, name, color) = resolve_cat(meta, cat_idx, lang);
        let ms = (sec as i64) * 1000;
        acc.entry(id)
            .and_modify(|e| e.2 = e.2.saturating_add(ms))
            .or_insert((name, color, ms));
    }
    let mut out: Vec<StCategoryShareView> = acc
        .into_iter()
        .map(|(id, (name, color_hex, duration_ms))| StCategoryShareView {
            id,
            name,
            color_hex,
            duration_ms,
        })
        .collect();
    out.sort_by(|a, b| {
        b.duration_ms
            .cmp(&a.duration_ms)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

#[derive(Default)]
struct ReAppAcc {
    sec: u32,
    doms: BTreeMap<String, u32>,
    titles: BTreeMap<String, u32>,
}

#[derive(Default)]
struct ReBlockAcc {
    start_min: u16,
    end_min: u16,
    dom_cat: u16,
    active_sec: u32,
    cat_sec: BTreeMap<u16, u32>,
    apps: BTreeMap<u16, ReAppAcc>,
    titles: BTreeMap<String, u32>,
}

impl ReBlockAcc {
    fn merge_from(&mut self, other: ReBlockAcc) {
        self.end_min = self.end_min.max(other.end_min);
        self.active_sec = self.active_sec.saturating_add(other.active_sec);
        for (c, s) in other.cat_sec {
            let entry = self.cat_sec.entry(c).or_insert(0);
            *entry = entry.saturating_add(s);
        }
        for (t, s) in other.titles {
            let entry = self.titles.entry(t).or_insert(0);
            *entry = entry.saturating_add(s);
        }
        for (app_idx, oapp) in other.apps {
            let entry = self.apps.entry(app_idx).or_default();
            entry.sec = entry.sec.saturating_add(oapp.sec);
            for (d, s) in oapp.doms {
                let d_entry = entry.doms.entry(d).or_insert(0);
                *d_entry = d_entry.saturating_add(s);
            }
            for (t, s) in oapp.titles {
                let t_entry = entry.titles.entry(t).or_insert(0);
                *t_entry = t_entry.saturating_add(s);
            }
        }
    }

    fn into_view(self, meta: &StoredScreenTimeMeta, date: NaiveDate, lang: AppLang) -> StBlockView {
        let (dominant_cat_id, dominant_cat_name, dominant_color) =
            resolve_cat(meta, self.dom_cat, lang);
        let cats_vec: Vec<(u16, u32)> = self.cat_sec.into_iter().collect();
        let categories = build_cat_share_views(meta, &cats_vec, lang);

        let mut apps: Vec<StAppUsageView> = Vec::with_capacity(self.apps.len());
        for (app_idx, aacc) in self.apps {
            if aacc.sec == 0 {
                continue;
            }
            let Some(app_entry) = meta.apps.get(app_idx as usize) else {
                continue;
            };
            let (category_id, category_name, category_color) =
                resolve_cat(meta, app_entry.cat, lang);
            let mut domains: Vec<StDomainUsageView> = aacc
                .doms
                .into_iter()
                .filter(|(_, s)| *s > 0)
                .map(|(domain, s)| StDomainUsageView {
                    friendly_name: friendly_site_name(&domain),
                    domain,
                    duration_ms: (s as i64) * 1000,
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
                .max_by(|(ta, sa), (tb, sb)| sa.cmp(sb).then_with(|| tb.cmp(ta)))
                .map(|(t, _)| t);
            apps.push(StAppUsageView {
                exe_key: app_entry.exe.clone(),
                display_name: app_entry.name.clone(),
                category_id,
                category_name,
                category_color,
                duration_ms: (aacc.sec as i64) * 1000,
                is_browser: app_entry.browser,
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

        let primary_title = self
            .titles
            .into_iter()
            .max_by(|(ta, sa), (tb, sb)| sa.cmp(sb).then_with(|| tb.cmp(ta)))
            .map(|(t, _)| t);

        let top_app_tuple = apps.first().map(|a| {
            (
                a.display_name.as_str(),
                a.is_browser,
                a.domains.first().map(|d| d.domain.as_str()),
            )
        });
        let suggested_color = suggested_calendar_color_for_cat(&dominant_cat_id);
        let suggested_title = build_suggested_event_title(
            &dominant_cat_name,
            primary_title.as_deref(),
            top_app_tuple,
        );

        StBlockView {
            date,
            start_min: self.start_min,
            end_min: self.end_min,
            dominant_cat_id,
            dominant_cat_name,
            dominant_color,
            active_ms: (self.active_sec as i64) * 1000,
            primary_title,
            suggested_color,
            suggested_title,
            categories,
            apps,
        }
    }
}

fn reconstruct_blocks(
    meta: &StoredScreenTimeMeta,
    day: &StoredScreenTimeDay,
    bucket_mins: u16,
    lang: AppLang,
) -> Vec<StBlockView> {
    if day.blocks.is_empty() {
        return Vec::new();
    }
    let eff_bucket: u16 = if bucket_mins <= 22 {
        15
    } else if bucket_mins <= 45 {
        30
    } else {
        60
    };

    if eff_bucket == 15 {
        let mut sorted: Vec<&SyncBlock> = day.blocks.iter().collect();
        sorted.sort_by_key(|b| (b.s, b.e));
        let mut merged: Vec<ReBlockAcc> = Vec::with_capacity(sorted.len());
        for blk in sorted {
            if blk.e <= blk.s || blk.sec == 0 {
                continue;
            }
            let mut acc = ReBlockAcc {
                start_min: blk.s.min(1440),
                end_min: blk.e.min(1440),
                dom_cat: blk.cat,
                active_sec: blk.sec,
                cat_sec: BTreeMap::new(),
                apps: BTreeMap::new(),
                titles: BTreeMap::new(),
            };
            if blk.cats.is_empty() {
                acc.cat_sec.insert(blk.cat, blk.sec);
            } else {
                for &(c, s) in &blk.cats {
                    if s > 0 {
                        let entry = acc.cat_sec.entry(c).or_insert(0);
                        *entry = entry.saturating_add(s);
                    }
                }
            }
            if let Some(ref t) = blk.title {
                let tr = t.trim();
                if !tr.is_empty() {
                    let entry = acc.titles.entry(tr.to_string()).or_insert(0);
                    *entry = entry.saturating_add(blk.sec);
                }
            }
            for ba in &blk.apps {
                if ba.sec == 0 {
                    continue;
                }
                let app_entry = acc.apps.entry(ba.app).or_default();
                app_entry.sec = app_entry.sec.saturating_add(ba.sec);
                for (dom, dsec) in &ba.doms {
                    if *dsec > 0 {
                        let d_entry = app_entry.doms.entry(dom.clone()).or_insert(0);
                        *d_entry = d_entry.saturating_add(*dsec);
                    }
                }
                if let Some(ref t) = ba.title {
                    let tr = t.trim();
                    if !tr.is_empty() {
                        let t_entry = app_entry.titles.entry(tr.to_string()).or_insert(0);
                        *t_entry = t_entry.saturating_add(ba.sec);
                    }
                }
            }

            if let Some(prev) = merged.last_mut()
                && prev.end_min == acc.start_min && prev.dom_cat == acc.dom_cat {
                    prev.merge_from(acc);
                    continue;
                }
            merged.push(acc);
        }
        return merged
            .into_iter()
            .map(|b| b.into_view(meta, day.date, lang))
            .collect();
    }

    // 30m 或 60m 重聚合
    let slot_count = 1440usize.div_ceil(eff_bucket as usize);
    let mut slots: Vec<ReBlockAcc> = (0..slot_count)
        .map(|i| ReBlockAcc {
            start_min: ((i as u16) * eff_bucket).min(1440),
            end_min: (((i + 1) as u16) * eff_bucket).min(1440),
            ..ReBlockAcc::default()
        })
        .collect();

    for blk in &day.blocks {
        if blk.e <= blk.s || blk.sec == 0 {
            continue;
        }
        let s = blk.s.min(1440);
        let e = blk.e.min(1440);
        if e <= s {
            continue;
        }
        let total_span = (e - s) as f64;
        let first_slot = (s / eff_bucket) as usize;
        let last_slot = ((e - 1) / eff_bucket).min((slot_count - 1) as u16) as usize;

        for (slot_idx, slot) in slots
            .iter_mut()
            .enumerate()
            .take(last_slot + 1)
            .skip(first_slot)
        {
            let slot_s = (slot_idx as u16) * eff_bucket;
            let slot_e = (slot_s + eff_bucket).min(1440);
            let ov_min = e.min(slot_e).saturating_sub(s.max(slot_s));
            if ov_min == 0 {
                continue;
            }
            let ratio = (ov_min as f64) / total_span;
            let ov_sec = ((blk.sec as f64) * ratio).round() as u32;
            if ov_sec == 0 {
                continue;
            }
            slot.active_sec = slot.active_sec.saturating_add(ov_sec);

            if blk.cats.is_empty() {
                let entry = slot.cat_sec.entry(blk.cat).or_insert(0);
                *entry = entry.saturating_add(ov_sec);
            } else {
                let mut added_any = false;
                for &(c, c_sec) in &blk.cats {
                    let part = ((c_sec as f64) * ratio).round() as u32;
                    if part > 0 {
                        let entry = slot.cat_sec.entry(c).or_insert(0);
                        *entry = entry.saturating_add(part);
                        added_any = true;
                    }
                }
                if !added_any {
                    let entry = slot.cat_sec.entry(blk.cat).or_insert(0);
                    *entry = entry.saturating_add(ov_sec);
                }
            }

            if let Some(ref t) = blk.title {
                let tr = t.trim();
                if !tr.is_empty() {
                    let entry = slot.titles.entry(tr.to_string()).or_insert(0);
                    *entry = entry.saturating_add(ov_sec);
                }
            }

            for ba in &blk.apps {
                let a_sec = ((ba.sec as f64) * ratio).round() as u32;
                if a_sec == 0 {
                    continue;
                }
                let app_entry = slot.apps.entry(ba.app).or_default();
                app_entry.sec = app_entry.sec.saturating_add(a_sec);
                for (dom, dsec) in &ba.doms {
                    let d_part = ((*dsec as f64) * ratio).round() as u32;
                    if d_part > 0 {
                        let d_entry = app_entry.doms.entry(dom.clone()).or_insert(0);
                        *d_entry = d_entry.saturating_add(d_part);
                    }
                }
                if let Some(ref t) = ba.title {
                    let tr = t.trim();
                    if !tr.is_empty() {
                        let t_entry = app_entry.titles.entry(tr.to_string()).or_insert(0);
                        *t_entry = t_entry.saturating_add(a_sec);
                    }
                }
            }
        }
    }

    let slot_cap_sec = (eff_bucket as u32) * 60;
    let mut merged: Vec<(usize, ReBlockAcc)> = Vec::new();
    for (slot_idx, mut slot) in slots.into_iter().enumerate() {
        if slot.active_sec == 0 || slot.cat_sec.is_empty() {
            continue;
        }
        slot.active_sec = slot.active_sec.min(slot_cap_sec);
        let dom_cat = slot
            .cat_sec
            .iter()
            .max_by(|(ca, sa), (cb, sb)| {
                let ida = meta
                    .categories
                    .get(**ca as usize)
                    .map(|c| c.id.as_str())
                    .unwrap_or("");
                let idb = meta
                    .categories
                    .get(**cb as usize)
                    .map(|c| c.id.as_str())
                    .unwrap_or("");
                sa.cmp(sb).then_with(|| idb.cmp(ida))
            })
            .map(|(&c, _)| c)
            .unwrap_or(0);
        slot.dom_cat = dom_cat;

        if let Some((last_idx, prev)) = merged.last_mut()
            && *last_idx + 1 == slot_idx && prev.dom_cat == slot.dom_cat {
                *last_idx = slot_idx;
                prev.merge_from(slot);
                continue;
            }
        merged.push((slot_idx, slot));
    }

    merged
        .into_iter()
        .map(|(_, b)| b.into_view(meta, day.date, lang))
        .collect()
}

/// 从本地持久化存储的紧凑日数据纯内存重建移动端完整日视图（分桶重聚合 + 泳道合并 + 离开空白 + 分类本地化）。
pub fn reconstruct_day_view(
    meta: &StoredScreenTimeMeta,
    day: &StoredScreenTimeDay,
    bucket_mins: u16,
    merge_gap_mins: u16,
    max_lanes: u8,
    lang: AppLang,
) -> StDayView {
    let categories = build_cat_share_views(meta, &day.categories, lang);

    let mut away_gaps: Vec<StAwayGapView> = day
        .away_gaps
        .iter()
        .map(|&(s, e, dur_sec)| StAwayGapView {
            start_min_f: (s as f32) / 10.0,
            end_min_f: (e as f32) / 10.0,
            duration_ms: (dur_sec as i64) * 1000,
        })
        .collect();
    away_gaps.sort_by(|a, b| a.start_min_f.total_cmp(&b.start_min_f));

    let blocks = reconstruct_blocks(meta, day, bucket_mins, lang);

    // 统计当日泳道主题总时长
    let mut thread_dur: BTreeMap<u16, i64> = BTreeMap::new();
    for m in &day.moments {
        if m.sec == 0 {
            continue;
        }
        if (m.th as usize) < meta.threads.len() {
            let entry = thread_dur.entry(m.th).or_insert(0);
            *entry = entry.saturating_add((m.sec as i64) * 1000);
        }
    }

    let mut threads: Vec<StThreadSummaryView> = thread_dur
        .into_iter()
        .filter_map(|(th_idx, duration_ms)| {
            let th = meta.threads.get(th_idx as usize)?;
            let (category_id, category_name, category_color) = resolve_cat(meta, th.cat, lang);
            Some(StThreadSummaryView {
                key: th.key.clone(),
                name: th.name.clone(),
                color_index: th.color_idx,
                domain: th.domain.clone(),
                duration_ms,
                category_id,
                category_name,
                category_color,
            })
        })
        .collect();
    threads.sort_by(|a, b| {
        b.duration_ms
            .cmp(&a.duration_ms)
            .then_with(|| a.key.cmp(&b.key))
    });

    // 构建并行泳道列（精确对齐 ScreenTimeDayData::build_lane_blocks）
    let max_lanes_usize = max_lanes.clamp(2, 8) as usize;
    let has_rest = threads.len() > max_lanes_usize;
    let top_count = if has_rest {
        max_lanes_usize - 1
    } else {
        threads.len()
    };
    let top_keys: Vec<&str> = threads
        .iter()
        .take(top_count)
        .map(|t| t.key.as_str())
        .collect();

    let col_count = top_keys.len() + usize::from(has_rest);
    let mut lanes: Vec<Vec<StLaneBlockView>> = (0..col_count).map(|_| Vec::new()).collect();
    let mut rep_ms: Vec<Vec<i64>> = (0..col_count).map(|_| Vec::new()).collect();

    let mut sorted_moments: Vec<&SyncMoment> = day.moments.iter().collect();
    sorted_moments.sort_by_key(|m| (m.s, m.e, m.th));
    let gap_f = merge_gap_mins as f32;

    for m in sorted_moments {
        if m.sec == 0 {
            continue;
        }
        let Some(th) = meta.threads.get(m.th as usize) else {
            continue;
        };
        let (col_idx, is_rest) = match top_keys.iter().position(|&k| k == th.key.as_str()) {
            Some(idx) => (idx, false),
            None if has_rest => (top_keys.len(), true),
            _ => continue,
        };

        let start_min_f = (m.s as f32) / 10.0;
        let end_min_f = (m.e as f32) / 10.0;
        let active_ms = (m.sec as i64) * 1000;
        let session_count = m.n.max(1);
        let (category_id, category_name, category_color) = resolve_cat(meta, th.cat, lang);
        let (app_name, exe_key, is_browser) = if m.app != SYNC_NONE_APP {
            if let Some(a) = meta.apps.get(m.app as usize) {
                (a.name.clone(), a.exe.clone(), a.browser)
            } else {
                (th.name.clone(), String::new(), false)
            }
        } else {
            (th.name.clone(), String::new(), false)
        };
        let title = m
            .t
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| th.name.clone());
        let suggested_color = suggested_calendar_color_for_cat(&category_id);
        let suggested_title = build_suggested_event_title(
            &category_name,
            (!title.is_empty()).then_some(title.as_str()),
            Some((
                app_name.as_str(),
                is_browser || is_browser_exe(&exe_key),
                th.domain.as_deref(),
            )),
        );

        let list = &mut lanes[col_idx];
        let reps = &mut rep_ms[col_idx];
        let can_merge = !is_rest
            && merge_gap_mins > 0
            && list.last().is_some_and(|last| {
                let gap = start_min_f - last.end_min_f;
                let crossed_away = away_gaps
                    .iter()
                    .any(|g| g.end_min_f > last.end_min_f && g.start_min_f < start_min_f);
                !crossed_away && (-0.25..=gap_f).contains(&gap)
            });

        if can_merge {
            let last = list.last_mut().unwrap();
            let last_rep = reps.last_mut().unwrap();
            last.end_min_f = last.end_min_f.max(end_min_f);
            last.active_ms = last.active_ms.saturating_add(active_ms);
            last.session_count = last.session_count.saturating_add(session_count);
            if active_ms > *last_rep && !title.is_empty() {
                *last_rep = active_ms;
                last.title = title;
                last.app_name = app_name;
                last.exe_key = exe_key;
                last.suggested_title = suggested_title;
            }
        } else {
            list.push(StLaneBlockView {
                thread_key: th.key.clone(),
                thread_name: th.name.clone(),
                color_index: th.color_idx,
                start_min_f,
                end_min_f,
                active_ms,
                title,
                app_name,
                exe_key,
                domain: th.domain.clone(),
                category_id,
                category_name,
                category_color,
                session_count,
                is_rest,
                suggested_color,
                suggested_title,
            });
            reps.push(active_ms);
        }
    }

    StDayView {
        date: day.date,
        total_active_ms: (day.total_sec as i64) * 1000,
        first_active_min: day.first_min,
        last_active_min: day.last_min,
        has_detail: day.has_detail,
        categories,
        threads,
        lanes,
        away_gaps,
        blocks,
    }
}

/// 纯内存重建月/年视图单日分类汇总。
pub fn reconstruct_summary_view(
    meta: &StoredScreenTimeMeta,
    summary: &SyncDaySummary,
    lang: AppLang,
) -> StDaySummaryView {
    let categories = build_cat_share_views(meta, &summary.cats, lang);
    let dominant_color = categories.first().map(|c| c.color_hex);
    StDaySummaryView {
        date: summary.d,
        total_active_ms: (summary.sec as i64) * 1000,
        dominant_color,
        categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn validate_sync_snapshot_rejects_bad_schema_indices_and_time_bounds() {
        let valid = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-24T10:00:00+08:00".into(),
            source_device: "PC".into(),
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
                key: "repo:day0".into(),
                name: "day0".into(),
                cat: 0,
                color_idx: 2,
                domain: None,
            }],
            summaries: vec![SyncDaySummary {
                d: d(2026, 12, 24),
                sec: 1800,
                cats: vec![(0, 1800)],
            }],
            days: vec![SyncDayDetail {
                d: d(2026, 12, 24),
                sec: 1800,
                first_m: Some(600),
                last_m: Some(630),
                cats: vec![(0, 1800)],
                gaps: vec![(6300, 7800, 9000)],
                blocks: vec![SyncBlock {
                    s: 600,
                    e: 630,
                    cat: 0,
                    sec: 1800,
                    cats: vec![(0, 1800)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: 1800,
                        doms: vec![],
                        title: Some("sync.rs".into()),
                    }],
                    title: Some("sync.rs".into()),
                }],
                moments: vec![SyncMoment {
                    th: 0,
                    app: SYNC_NONE_APP,
                    s: 6000,
                    e: 6300,
                    sec: 1800,
                    n: 1,
                    t: None,
                }],
            }],
        };
        assert!(validate_sync_snapshot(&valid).is_ok());

        let mut bad_ver = valid.clone();
        bad_ver.schema_version = 99;
        assert!(validate_sync_snapshot(&bad_ver).is_err());

        let mut bad_app_cat = valid.clone();
        bad_app_cat.apps[0].cat = 3;
        assert!(validate_sync_snapshot(&bad_app_cat).is_err());

        let mut bad_blk_app = valid.clone();
        bad_blk_app.days[0].blocks[0].apps[0].app = 5;
        assert!(validate_sync_snapshot(&bad_blk_app).is_err());

        let mut bad_moment_th = valid.clone();
        bad_moment_th.days[0].moments[0].th = 2;
        assert!(validate_sync_snapshot(&bad_moment_th).is_err());

        let mut bad_moment_app = valid.clone();
        bad_moment_app.days[0].moments[0].app = 4;
        assert!(validate_sync_snapshot(&bad_moment_app).is_err());

        let mut bad_moment_time = valid.clone();
        bad_moment_time.days[0].moments[0].e = 14401;
        assert!(validate_sync_snapshot(&bad_moment_time).is_err());

        let mut bad_moment_order = valid.clone();
        bad_moment_order.days[0].moments[0].s = 6400;
        bad_moment_order.days[0].moments[0].e = 6300;
        assert!(validate_sync_snapshot(&bad_moment_order).is_err());

        let mut bad_block_time = valid.clone();
        bad_block_time.days[0].blocks[0].e = 1441;
        assert!(validate_sync_snapshot(&bad_block_time).is_err());

        let mut bad_gap = valid.clone();
        bad_gap.days[0].gaps[0] = (8000, 7000, 100);
        assert!(validate_sync_snapshot(&bad_gap).is_err());

        let mut bad_day_range = valid.clone();
        bad_day_range.days[0].first_m = Some(700);
        bad_day_range.days[0].last_m = Some(600);
        assert!(validate_sync_snapshot(&bad_day_range).is_err());
    }

    #[test]
    fn merge_snapshots_remaps_divergent_dictionaries_and_preserves_existing_detail() {
        // existing 词典顺序: cats=[video, dev], apps=[chrome, code], threads=[bili, repo:day0]
        let existing = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-20T18:00:00+08:00".into(),
            source_device: "OldPC".into(),
            categories: vec![
                SyncCategoryEntry {
                    id: "video".into(),
                    name: "影音视频".into(),
                    color: 0xEA8C38,
                },
                SyncCategoryEntry {
                    id: "development".into(),
                    name: "开发编程".into(),
                    color: 0x4C7DF0,
                },
            ],
            apps: vec![
                SyncAppEntry {
                    exe: "chrome.exe".into(),
                    name: "Chrome".into(),
                    cat: 0,
                    browser: true,
                },
                SyncAppEntry {
                    exe: "code.exe".into(),
                    name: "VS Code".into(),
                    cat: 1,
                    browser: false,
                },
            ],
            threads: vec![
                SyncThreadEntry {
                    key: "site:bilibili.com".into(),
                    name: "哔哩哔哩".into(),
                    cat: 0,
                    color_idx: 1,
                    domain: Some("bilibili.com".into()),
                },
                SyncThreadEntry {
                    key: "repo:day0".into(),
                    name: "day0".into(),
                    cat: 1,
                    color_idx: 0,
                    domain: None,
                },
            ],
            summaries: vec![
                SyncDaySummary {
                    d: d(2026, 11, 20),
                    sec: 3600,
                    cats: vec![(1, 2400), (0, 1200)],
                },
                SyncDaySummary {
                    d: d(2026, 12, 20),
                    sec: 1800,
                    cats: vec![(1, 1800)],
                },
            ],
            days: vec![
                // 旧日 2026-11-20 在 existing 有 detail，而 incoming 只有 summary
                SyncDayDetail {
                    d: d(2026, 11, 20),
                    sec: 3600,
                    first_m: Some(600),
                    last_m: Some(660),
                    cats: vec![(1, 2400), (0, 1200)],
                    gaps: vec![],
                    blocks: vec![SyncBlock {
                        s: 600,
                        e: 660,
                        cat: 1,
                        sec: 3600,
                        cats: vec![(1, 2400), (0, 1200)],
                        apps: vec![SyncBlockApp {
                            app: 1,
                            sec: 2400,
                            doms: vec![],
                            title: Some("old-detail.rs".into()),
                        }],
                        title: Some("old-detail.rs".into()),
                    }],
                    moments: vec![SyncMoment {
                        th: 1,
                        app: 1,
                        s: 6000,
                        e: 6400,
                        sec: 2400,
                        n: 2,
                        t: Some("old-detail.rs".into()),
                    }],
                },
                SyncDayDetail {
                    d: d(2026, 12, 20),
                    sec: 1800,
                    first_m: Some(540),
                    last_m: Some(570),
                    cats: vec![(1, 1800)],
                    gaps: vec![],
                    blocks: vec![],
                    moments: vec![],
                },
            ],
        };

        // incoming 更新且词典顺序完全反转 + 新增 ai 分类与 claude 主题
        let incoming = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-24T18:00:00+08:00".into(),
            source_device: "NewPC".into(),
            categories: vec![
                SyncCategoryEntry {
                    id: "ai".into(),
                    name: "AI 助手".into(),
                    color: 0x9478E6,
                },
                SyncCategoryEntry {
                    id: "development".into(),
                    name: "开发编程".into(),
                    color: 0x4C7DF0,
                },
                SyncCategoryEntry {
                    id: "video".into(),
                    name: "影音视频".into(),
                    color: 0xEA8C38,
                },
            ],
            apps: vec![
                SyncAppEntry {
                    exe: "CODE.EXE".into(),
                    name: "VS Code".into(),
                    cat: 1,
                    browser: false,
                },
                SyncAppEntry {
                    exe: "msedge.exe".into(),
                    name: "Edge".into(),
                    cat: 0,
                    browser: true,
                },
            ],
            threads: vec![
                SyncThreadEntry {
                    key: "site:claude.ai".into(),
                    name: "Claude".into(),
                    cat: 0,
                    color_idx: 8,
                    domain: Some("claude.ai".into()),
                },
                SyncThreadEntry {
                    key: "repo:day0".into(),
                    name: "day0".into(),
                    cat: 1,
                    color_idx: 0,
                    domain: None,
                },
            ],
            summaries: vec![
                // 仅含 11-20 summary，无 detail
                SyncDaySummary {
                    d: d(2026, 11, 20),
                    sec: 3600,
                    cats: vec![(1, 2400), (2, 1200)],
                },
                SyncDaySummary {
                    d: d(2026, 12, 20),
                    sec: 2700,
                    cats: vec![(0, 2700)],
                },
                SyncDaySummary {
                    d: d(2026, 12, 24),
                    sec: 900,
                    cats: vec![(1, 900)],
                },
            ],
            days: vec![
                SyncDayDetail {
                    d: d(2026, 12, 20),
                    sec: 2700,
                    first_m: Some(600),
                    last_m: Some(645),
                    cats: vec![(0, 2700)],
                    gaps: vec![],
                    blocks: vec![SyncBlock {
                        s: 600,
                        e: 645,
                        cat: 0,
                        sec: 2700,
                        cats: vec![(0, 2700)],
                        apps: vec![SyncBlockApp {
                            app: 1,
                            sec: 2700,
                            doms: vec![("claude.ai".into(), 2700)],
                            title: Some("架构评审".into()),
                        }],
                        title: Some("架构评审".into()),
                    }],
                    moments: vec![SyncMoment {
                        th: 0,
                        app: 1,
                        s: 6000,
                        e: 6450,
                        sec: 2700,
                        n: 1,
                        t: Some("架构评审".into()),
                    }],
                },
                SyncDayDetail {
                    d: d(2026, 12, 24),
                    sec: 900,
                    first_m: Some(720),
                    last_m: Some(735),
                    cats: vec![(1, 900)],
                    gaps: vec![],
                    blocks: vec![],
                    moments: vec![SyncMoment {
                        th: 1,
                        app: 0,
                        s: 7200,
                        e: 7350,
                        sec: 900,
                        n: 1,
                        t: None,
                    }],
                },
            ],
        };

        let merged = merge_screen_time_snapshots(&existing, &incoming);
        validate_sync_snapshot(&merged).expect("merged snapshot must be valid");
        assert_eq!(merged.source_device, "NewPC");
        assert_eq!(merged.exported_at, "2026-12-24T18:00:00+08:00");
        assert_eq!(merged.summaries.len(), 3);
        assert_eq!(merged.days.len(), 3);

        // 验证 2026-11-20 保留了 existing 的 detail，且词典下标指向正确的 development / VS Code / repo:day0
        let d_old = merged.days.iter().find(|x| x.d == d(2026, 11, 20)).unwrap();
        assert_eq!(d_old.blocks.len(), 1);
        assert_eq!(merged.categories[d_old.blocks[0].cat as usize].id, "development");
        assert_eq!(merged.apps[d_old.blocks[0].apps[0].app as usize].name, "VS Code");
        assert_eq!(merged.threads[d_old.moments[0].th as usize].key, "repo:day0");

        // 验证 2026-12-20 采用了更新的 incoming detail，且指向 ai / Edge / site:claude.ai
        let d_mid = merged.days.iter().find(|x| x.d == d(2026, 12, 20)).unwrap();
        assert_eq!(d_mid.sec, 2700);
        assert_eq!(merged.categories[d_mid.blocks[0].cat as usize].id, "ai");
        assert_eq!(merged.apps[d_mid.blocks[0].apps[0].app as usize].name, "Edge");
        assert_eq!(merged.threads[d_mid.moments[0].th as usize].key, "site:claude.ai");

        // 验证 2026-12-24 来自 incoming 且重映射后的 app 复用了统一词典中的 VS Code
        let d_new = merged.days.iter().find(|x| x.d == d(2026, 12, 24)).unwrap();
        assert_eq!(merged.apps[d_new.moments[0].app as usize].name, "VS Code");
        assert_eq!(merged.threads[d_new.moments[0].th as usize].key, "repo:day0");
    }

    #[test]
    fn reconstruct_day_view_rebuckets_merges_lanes_respects_away_gaps_and_localizes() {
        let meta = StoredScreenTimeMeta {
            schema_version: 1,
            exported_at: "2026-12-24T20:00:00+08:00".into(),
            source_device: "WorkPC".into(),
            checksum: "abc".into(),
            categories: vec![
                SyncCategoryEntry {
                    id: "development".into(),
                    name: "开发编程".into(),
                    color: 0x4C7DF0,
                },
                SyncCategoryEntry {
                    id: "video".into(),
                    name: "影音视频".into(),
                    color: 0xEA8C38,
                },
                SyncCategoryEntry {
                    id: "communication".into(),
                    name: "沟通协作".into(),
                    color: 0x6366F1,
                },
            ],
            apps: vec![
                SyncAppEntry {
                    exe: "code.exe".into(),
                    name: "VS Code".into(),
                    cat: 0,
                    browser: false,
                },
                SyncAppEntry {
                    exe: "chrome.exe".into(),
                    name: "Chrome".into(),
                    cat: 1,
                    browser: true,
                },
                SyncAppEntry {
                    exe: "wechat.exe".into(),
                    name: "WeChat".into(),
                    cat: 2,
                    browser: false,
                },
            ],
            threads: vec![
                SyncThreadEntry {
                    key: "repo:day0".into(),
                    name: "day0".into(),
                    cat: 0,
                    color_idx: 0,
                    domain: None,
                },
                SyncThreadEntry {
                    key: "site:bilibili.com".into(),
                    name: "哔哩哔哩".into(),
                    cat: 1,
                    color_idx: 1,
                    domain: Some("bilibili.com".into()),
                },
                SyncThreadEntry {
                    key: "app:wechat.exe".into(),
                    name: "WeChat".into(),
                    cat: 2,
                    color_idx: 3,
                    domain: None,
                },
            ],
            total_days: 1,
            detail_days: 1,
            earliest_date: Some(d(2026, 12, 24)),
            latest_date: Some(d(2026, 12, 24)),
            latest_detail_date: Some(d(2026, 12, 24)),
        };

        let day = StoredScreenTimeDay {
            date: d(2026, 12, 24),
            total_sec: 2100,
            first_min: Some(600),
            last_min: Some(720),
            categories: vec![(0, 1500), (1, 400), (2, 200)],
            blocks: vec![
                SyncBlock {
                    s: 600,
                    e: 615,
                    cat: 0,
                    sec: 700,
                    cats: vec![(0, 700)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: 700,
                        doms: vec![],
                        title: Some("sync.rs".into()),
                    }],
                    title: Some("sync.rs".into()),
                },
                SyncBlock {
                    s: 615,
                    e: 630,
                    cat: 1,
                    sec: 400,
                    cats: vec![(1, 400)],
                    apps: vec![SyncBlockApp {
                        app: 1,
                        sec: 400,
                        doms: vec![("bilibili.com".into(), 400)],
                        title: None,
                    }],
                    title: None,
                },
                SyncBlock {
                    s: 630,
                    e: 645,
                    cat: 0,
                    sec: 800,
                    cats: vec![(0, 800)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: 800,
                        doms: vec![],
                        title: Some("storage.rs".into()),
                    }],
                    title: Some("storage.rs".into()),
                },
            ],
            // 10:00-10:05 与 10:08-10:15（间隔 3m <= 5m）应合并；11:10-11:20 跨 10:20-11:00 away_gap 不得合并
            moments: vec![
                SyncMoment {
                    th: 0,
                    app: 0,
                    s: 6000,
                    e: 6050,
                    sec: 300,
                    n: 1,
                    t: Some("a.rs".into()),
                },
                SyncMoment {
                    th: 0,
                    app: 0,
                    s: 6080,
                    e: 6150,
                    sec: 420,
                    n: 2,
                    t: Some("sync.rs".into()),
                },
                SyncMoment {
                    th: 1,
                    app: 1,
                    s: 6150,
                    e: 6200,
                    sec: 400,
                    n: 1,
                    t: None,
                },
                SyncMoment {
                    th: 2,
                    app: 2,
                    s: 6200,
                    e: 6230,
                    sec: 200,
                    n: 1,
                    t: None,
                },
                SyncMoment {
                    th: 0,
                    app: 0,
                    s: 6700,
                    e: 6800,
                    sec: 600,
                    n: 1,
                    t: Some("after-away.rs".into()),
                },
            ],
            away_gaps: vec![(6250, 6650, 2400)],
            has_detail: true,
            source_exported_at: "2026-12-24T20:00:00+08:00".into(),
        };

        // 15m 保持 3 块；JA 分类名称正确本地化；max_lanes=2 时产生 1 个主泳道 + 1 个 rest 溢出泳道
        let v15 = reconstruct_day_view(&meta, &day, 15, 5, 2, AppLang::Ja);
        assert_eq!(v15.blocks.len(), 3);
        assert_eq!(v15.blocks[0].dominant_cat_name, "開発");
        assert_eq!(v15.blocks[1].dominant_cat_name, "動画");
        assert_eq!(v15.blocks[1].suggested_title, "哔哩哔哩");
        assert_eq!(v15.blocks[0].suggested_title, "sync.rs");
        assert!(!v15.blocks[0].suggested_title.contains('·'));

        assert_eq!(v15.lanes.len(), 2);
        // 主泳道 (repo:day0): 前两段合并为 600.0..615.0（session_count=3，标题取更长段 sync.rs），离开后一段独立
        assert_eq!(v15.lanes[0].len(), 2);
        assert!((v15.lanes[0][0].start_min_f - 600.0).abs() < 0.01);
        assert!((v15.lanes[0][0].end_min_f - 615.0).abs() < 0.01);
        assert_eq!(v15.lanes[0][0].session_count, 3);
        assert_eq!(v15.lanes[0][0].title, "sync.rs");
        assert!(!v15.lanes[0][0].is_rest);
        // 溢出泳道：包含 bilibili 与 WeChat 且 is_rest == true、不跨线程合并
        assert_eq!(v15.lanes[1].len(), 2);
        assert!(v15.lanes[1].iter().all(|b| b.is_rest));

        // 30m 重聚合：10:00-10:30 主导为 dev (700 > 400)，10:30-11:00 主导为 dev (800)，相邻同主导分类合并成 1 块 10:00-11:00
        let v30 = reconstruct_day_view(&meta, &day, 30, 5, 6, AppLang::Zh);
        assert_eq!(v30.blocks.len(), 1);
        assert_eq!(v30.blocks[0].start_min, 600);
        assert_eq!(v30.blocks[0].end_min, 660);
        assert_eq!(v30.blocks[0].dominant_cat_id, "development");
        assert_eq!(v30.blocks[0].dominant_cat_name, "开发编程");
        assert_eq!(v30.blocks[0].active_ms, 1_900_000);
        // max_lanes=6 且只有 3 个主题：不生成 rest 溢出列
        assert_eq!(v30.lanes.len(), 3);
        assert!(v30.lanes.iter().flatten().all(|b| !b.is_rest));

        // 60m 重聚合：合并为 10:00-11:00 单块
        let v60 = reconstruct_day_view(&meta, &day, 60, 5, 6, AppLang::Zh);
        assert_eq!(v60.blocks.len(), 1);
        assert_eq!(v60.blocks[0].start_min, 600);
        assert_eq!(v60.blocks[0].end_min, 660);
        assert_eq!(v60.blocks[0].active_ms, 1_900_000);

        // reconstruct_summary_view
        let sum_view = reconstruct_summary_view(
            &meta,
            &SyncDaySummary {
                d: d(2026, 12, 24),
                sec: 2100,
                cats: vec![(1, 400), (0, 1500)],
            },
            AppLang::Ja,
        );
        assert_eq!(sum_view.total_active_ms, 2_100_000);
        assert_eq!(sum_view.dominant_color, Some(0x4C7DF0));
        assert_eq!(sum_view.categories[0].name, "開発");
    }

    #[test]
    fn reconstruct_day_view_saturates_extreme_u32_durations_and_skips_zero_sec_moments() {
        let meta = StoredScreenTimeMeta {
            schema_version: 1,
            exported_at: "2026-12-24T20:00:00Z".into(),
            source_device: "Crafted".into(),
            checksum: "cs".into(),
            categories: vec![SyncCategoryEntry {
                id: "development".into(),
                name: "开发编程".into(),
                color: 0x4C7DF0,
            }],
            apps: vec![SyncAppEntry {
                exe: "chrome.exe".into(),
                name: "Chrome".into(),
                cat: 0,
                browser: true,
            }],
            threads: vec![
                SyncThreadEntry {
                    key: "repo:active".into(),
                    name: "active".into(),
                    cat: 0,
                    color_idx: 0,
                    domain: None,
                },
                SyncThreadEntry {
                    key: "repo:phantom".into(),
                    name: "phantom".into(),
                    cat: 0,
                    color_idx: 1,
                    domain: None,
                },
            ],
            total_days: 1,
            detail_days: 1,
            earliest_date: Some(d(2026, 12, 24)),
            latest_date: Some(d(2026, 12, 24)),
            latest_detail_date: Some(d(2026, 12, 24)),
        };

        let huge = u32::MAX - 10;
        let day = StoredScreenTimeDay {
            date: d(2026, 12, 24),
            total_sec: huge,
            first_min: Some(600),
            last_min: Some(660),
            categories: vec![(0, huge)],
            blocks: vec![
                SyncBlock {
                    s: 600,
                    e: 615,
                    cat: 0,
                    sec: huge,
                    cats: vec![(0, huge), (0, 100)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: huge,
                        doms: vec![("github.com".into(), huge), ("github.com".into(), 100)],
                        title: Some("huge.rs".into()),
                    }],
                    title: Some("huge.rs".into()),
                },
                SyncBlock {
                    s: 615,
                    e: 630,
                    cat: 0,
                    sec: huge,
                    cats: vec![(0, huge)],
                    apps: vec![SyncBlockApp {
                        app: 0,
                        sec: huge,
                        doms: vec![("github.com".into(), huge)],
                        title: Some("huge.rs".into()),
                    }],
                    title: Some("huge.rs".into()),
                },
            ],
            moments: vec![
                SyncMoment {
                    th: 0,
                    app: 0,
                    s: 6000,
                    e: 6150,
                    sec: 900,
                    n: 1,
                    t: Some("active.rs".into()),
                },
                // sec == 0 不得产生幽灵主题或零时长泳道块
                SyncMoment {
                    th: 1,
                    app: 0,
                    s: 6150,
                    e: 6200,
                    sec: 0,
                    n: 1,
                    t: Some("zero.rs".into()),
                },
            ],
            away_gaps: vec![],
            has_detail: true,
            source_exported_at: "2026-12-24T20:00:00Z".into(),
        };

        for bucket in [15u16, 30, 60] {
            let view = reconstruct_day_view(&meta, &day, bucket, 5, 6, AppLang::Zh);
            assert_eq!(view.blocks.len(), 1);
            assert_eq!(view.blocks[0].categories[0].duration_ms, (u32::MAX as i64) * 1000);
            assert_eq!(view.blocks[0].apps[0].duration_ms, (u32::MAX as i64) * 1000);
            assert_eq!(
                view.blocks[0].apps[0].domains[0].duration_ms,
                (u32::MAX as i64) * 1000
            );
            if bucket == 15 {
                assert_eq!(view.blocks[0].active_ms, (u32::MAX as i64) * 1000);
            }
            // 仅保留非零时刻的 active 主题，绝不包含 phantom 幽灵主题
            assert_eq!(view.threads.len(), 1);
            assert_eq!(view.threads[0].key, "repo:active");
            assert_eq!(view.lanes.len(), 1);
            assert_eq!(view.lanes[0].len(), 1);
        }
    }

    #[test]
    fn merge_snapshots_guards_u16_dictionary_capacity_without_wrap_or_none_app_collision() {
        let half = 35_000usize;
        let mk_side = |prefix: &str, exported_at: &str, day_date: NaiveDate| {
            let categories: Vec<SyncCategoryEntry> = (0..half)
                .map(|i| SyncCategoryEntry {
                    id: format!("{prefix}_cat_{i}"),
                    name: format!("{prefix}_cat_{i}"),
                    color: 0x4C7DF0,
                })
                .collect();
            let apps: Vec<SyncAppEntry> = (0..half)
                .map(|i| SyncAppEntry {
                    exe: format!("{prefix}_app_{i}.exe"),
                    name: format!("{prefix}_app_{i}"),
                    cat: i as u16,
                    browser: false,
                })
                .collect();
            let threads: Vec<SyncThreadEntry> = (0..half)
                .map(|i| SyncThreadEntry {
                    key: format!("{prefix}_th_{i}"),
                    name: format!("{prefix}_th_{i}"),
                    cat: i as u16,
                    color_idx: (i % 10) as u8,
                    domain: None,
                })
                .collect();
            let last = (half - 1) as u16;
            ScreenTimeSyncSnapshot {
                schema_version: 1,
                exported_at: exported_at.into(),
                source_device: prefix.into(),
                categories,
                apps,
                threads,
                summaries: vec![SyncDaySummary {
                    d: day_date,
                    sec: 900,
                    cats: vec![(last, 900)],
                }],
                days: vec![SyncDayDetail {
                    d: day_date,
                    sec: 900,
                    first_m: Some(600),
                    last_m: Some(615),
                    cats: vec![(last, 900)],
                    gaps: vec![],
                    blocks: vec![SyncBlock {
                        s: 600,
                        e: 615,
                        cat: last,
                        sec: 900,
                        cats: vec![(last, 900)],
                        apps: vec![
                            SyncBlockApp {
                                app: 0,
                                sec: 450,
                                doms: vec![],
                                title: None,
                            },
                            SyncBlockApp {
                                app: last,
                                sec: 450,
                                doms: vec![],
                                title: None,
                            },
                        ],
                        title: None,
                    }],
                    moments: vec![
                        SyncMoment {
                            th: 0,
                            app: last,
                            s: 6000,
                            e: 6075,
                            sec: 450,
                            n: 1,
                            t: None,
                        },
                        SyncMoment {
                            th: last,
                            app: last,
                            s: 6075,
                            e: 6150,
                            sec: 450,
                            n: 1,
                            t: None,
                        },
                    ],
                }],
            }
        };

        let existing = mk_side("a", "2026-12-20T10:00:00Z", d(2026, 12, 20));
        let incoming = mk_side("b", "2026-12-24T10:00:00Z", d(2026, 12, 24));

        let merged = merge_screen_time_snapshots(&existing, &incoming);
        assert_eq!(merged.categories.len(), u16::MAX as usize);
        assert_eq!(merged.apps.len(), SYNC_NONE_APP as usize);
        assert_eq!(merged.threads.len(), u16::MAX as usize);
        validate_sync_snapshot(&merged).expect("overflow-guarded merge must validate");

        let inc_day = merged.days.iter().find(|x| x.d == d(2026, 12, 24)).unwrap();
        // incoming 溢出的分类回落到 0
        assert_eq!(inc_day.blocks[0].cat, 0);
        // incoming 溢出的 block.apps[last] 被跳过，未溢出的 app 0 保留且 != SYNC_NONE_APP
        assert_eq!(inc_day.blocks[0].apps.len(), 1);
        assert_ne!(inc_day.blocks[0].apps[0].app, SYNC_NONE_APP);
        // incoming 未溢出的 th 0 保留且其溢出 app 映射为 SYNC_NONE_APP；溢出的 th last 时刻被跳过
        assert_eq!(inc_day.moments.len(), 1);
        assert_eq!(inc_day.moments[0].app, SYNC_NONE_APP);
    }
}
