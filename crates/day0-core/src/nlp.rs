use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::layout::{GridBlockKind, layout_day_timed};
use crate::model::{
    AppLang, CalendarColor, CalendarEvent, Recurrence, format_duration_short, format_minutes,
    weekday_short,
};

/// 时间约束：精确时刻 或 模糊时段窗口（如上午 8–12 点）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum TimeConstraint {
    Exact(u16),
    Window {
        start_min: u16,
        end_min: u16,
        kind: PeriodKind,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeriodKind {
    EarlyMorning,
    Morning,
    Noon,
    Afternoon,
    Evening,
}

impl PeriodKind {
    pub fn window(self) -> (u16, u16) {
        match self {
            Self::EarlyMorning => (7 * 60, 10 * 60),
            Self::Morning => (8 * 60, 12 * 60),
            Self::Noon => (12 * 60, 14 * 60),
            Self::Afternoon => (13 * 60, 18 * 60),
            Self::Evening => (18 * 60, 22 * 60),
        }
    }

    pub fn label(self, lang: AppLang) -> &'static str {
        match (lang, self) {
            (AppLang::Zh, Self::EarlyMorning) => "7–10点",
            (AppLang::Zh, Self::Morning) => "8–12点",
            (AppLang::Zh, Self::Noon) => "12–14点",
            (AppLang::Zh, Self::Afternoon) => "13–18点",
            (AppLang::Zh, Self::Evening) => "18–22点",
            (AppLang::Ja, Self::EarlyMorning) => "7–10時",
            (AppLang::Ja, Self::Morning) => "8–12時",
            (AppLang::Ja, Self::Noon) => "12–14時",
            (AppLang::Ja, Self::Afternoon) => "13–18時",
            (AppLang::Ja, Self::Evening) => "18–22時",
        }
    }
}

/// 识别出的自然语言高亮片段（用于左栏虚线下划线展示）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NlToken {
    pub kind: NlTokenKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NlTokenKind {
    Day,
    Time,
    Duration,
    Prep,
    FollowUp,
    Recurrence,
}

/// 自然语言解析产出的结构化排期意图。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParsedSchedule {
    pub title: String,
    pub date: Option<NaiveDate>,
    pub day_soft: bool,
    pub time: Option<TimeConstraint>,
    pub time_soft: bool,
    pub duration_mins: u16,
    pub has_explicit_duration: bool,
    pub prep_mins: Option<u16>,
    pub followup_mins: Option<u16>,
    pub recurrence: Recurrence,
    pub color: CalendarColor,
    pub tokens: Vec<NlToken>,
}

impl ParsedSchedule {
    /// 是否是精确时刻单点日程（可直接回车秒建，也可进入网格落位）。
    pub fn is_exact_single(&self) -> bool {
        matches!(self.time, Some(TimeConstraint::Exact(_))) && !self.day_soft && !self.time_soft
    }
}

/// 候选时段匹配等级：绿（全部满足）/ 黄（放宽 1 项软约束）/ 红（备选折中）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateTier {
    Perfect,
    Good,
    Fallback,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConstraintCheck {
    pub label: String,
    pub satisfied: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotCandidate {
    pub id: usize,
    pub date: NaiveDate,
    pub start_min: u16,
    pub end_min: u16,
    /// 自动寻找的不冲突会前准备块（起止分钟）
    pub prep_slot: Option<(u16, u16)>,
    /// 自动寻找的不冲突会后收尾块（起止分钟）
    pub followup_slot: Option<(u16, u16)>,
    pub tier: CandidateTier,
    pub checks: Vec<ConstraintCheck>,
}

/// 0ms 纯本地中/日/英自然语言日程解析器。
pub fn parse_nl_schedule(input: &str, today: NaiveDate, lang: AppLang) -> ParsedSchedule {
    let raw = input.trim();
    let mut work = raw.to_string();
    let mut tokens: Vec<NlToken> = Vec::new();

    // 1. 检测整体或局部软偏好词（尽量 / 最好 / できれば / ideally）
    let lower_all = raw.to_lowercase();
    let has_soft_day_cue = raw.contains("尽量周")
        || raw.contains("尽量下周")
        || raw.contains("尽量星期")
        || raw.contains("尽量明")
        || raw.contains("尽量今")
        || raw.contains("尽量后天")
        || raw.contains("最好周")
        || raw.contains("最好下周")
        || raw.contains("最好明")
        || raw.contains("できれば月")
        || raw.contains("できれば火")
        || raw.contains("できれば水")
        || raw.contains("できれば木")
        || raw.contains("できれば金")
        || raw.contains("できれば土")
        || raw.contains("できれば日")
        || raw.contains("できれば来週")
        || raw.contains("できれば明日")
        || lower_all.contains("ideally mon")
        || lower_all.contains("ideally tue")
        || lower_all.contains("ideally wed")
        || lower_all.contains("ideally thu")
        || lower_all.contains("ideally fri")
        || lower_all.contains("ideally sat")
        || lower_all.contains("ideally sun");
    let has_soft_time_cue = raw.contains("尽量上午")
        || raw.contains("尽量下午")
        || raw.contains("尽量早上")
        || raw.contains("尽量晚上")
        || raw.contains("最好上午")
        || raw.contains("最好下午")
        || raw.contains("最好早上")
        || raw.contains("最好晚上")
        || raw.contains("できれば午前")
        || raw.contains("できれば午後")
        || raw.contains("できれば朝")
        || raw.contains("できれば夜")
        || lower_all.contains("ideally in the")
        || lower_all.contains("ideally morning")
        || lower_all.contains("ideally afternoon")
        || lower_all.contains("ideally evening");

    // 2. 重复规则
    let recurrence = extract_recurrence(&mut work, &mut tokens);

    // 3. 会前准备 & 会后收尾缓冲块（先于普通时长抽取，防止被当作主时长）
    let prep_mins = extract_buffer_mins(
        &mut work,
        &["准备", "预热", "準備", "prep"],
        &["提前", "会前", "前に", "前"],
        NlTokenKind::Prep,
        &mut tokens,
    );
    let followup_mins = extract_buffer_mins(
        &mut work,
        &["收尾", "复盘", "整理", "跟进", "振り返り", "follow-up", "follow up", "followup"],
        &["会后", "後に", "留", "后"],
        NlTokenKind::FollowUp,
        &mut tokens,
    );

    // 4. 日期抽取
    let date = extract_date(&mut work, today, &mut tokens);

    // 5. 精确时段 / 精确时刻 / 模糊时段抽取
    let (time, range_dur) = extract_time(&mut work, &mut tokens);

    // 6. 时长抽取
    let (duration_mins, has_explicit_duration) = if let Some(d) = range_dur {
        (d.clamp(15, 8 * 60), true)
    } else if let Some(d) = extract_duration(&mut work, &mut tokens) {
        (d.clamp(15, 8 * 60), true)
    } else {
        (60, false)
    };

    // 清理残留连接词和标点得到干净标题
    let title = clean_title(&work);
    let color = infer_color(&title);

    // 如果用户明确指定了软偏好词，对应约束自动软化
    let _ = lang;
    ParsedSchedule {
        title,
        date,
        day_soft: has_soft_day_cue,
        time,
        time_soft: has_soft_time_cue,
        duration_mins,
        has_explicit_duration,
        prep_mins,
        followup_mins,
        recurrence,
        color,
        tokens,
    }
}

/// 根据当前排期约束，在可见日期窗口内自动求解全部不冲突的候选时段（按绿/黄/红分级）。
pub fn solve_candidates(
    spec: &ParsedSchedule,
    visible_days: &[NaiveDate],
    events: &[CalendarEvent],
    today: NaiveDate,
    now_mins: u16,
    lang: AppLang,
) -> Vec<SlotCandidate> {
    if visible_days.is_empty() {
        return Vec::new();
    }
    let dur = spec.duration_mins.clamp(15, 8 * 60);

    // 确定需要扫描的日期集合
    let target_day = spec.date.unwrap_or(today);
    let mut scan_days: Vec<NaiveDate> = visible_days.to_vec();
    if !scan_days.contains(&target_day) {
        scan_days.insert(0, target_day);
    }

    // 精确单点模式：优先直接给出精确时段（如该点无冲突标绿，有冲突仍给出该点附近备选）
    if let Some(TimeConstraint::Exact(exact_start)) = spec.time {
        if !spec.day_soft && !spec.time_soft {
            let busy = day_busy_intervals(events, target_day);
            let end_min = (exact_start + dur).min(24 * 60);
            let clash = has_conflict(&busy, exact_start, end_min);
            let prep_slot = spec
                .prep_mins
                .and_then(|pm| find_prep_slot(&busy, exact_start, pm));
            let followup_slot = spec
                .followup_mins
                .and_then(|fm| find_followup_slot(&busy, end_min, fm));
            let mut checks = vec![
                ConstraintCheck {
                    label: format!(
                        "{}/{} {}",
                        target_day.month(),
                        target_day.day(),
                        weekday_short(target_day, lang)
                    ),
                    satisfied: true,
                },
                ConstraintCheck {
                    label: format!("{}–{}", format_minutes(exact_start), format_minutes(end_min)),
                    satisfied: !clash,
                },
                ConstraintCheck {
                    label: format_duration_short(dur),
                    satisfied: true,
                },
            ];
            if let Some(pm) = spec.prep_mins {
                checks.push(ConstraintCheck {
                    label: prep_check_label(lang, pm),
                    satisfied: prep_slot.is_some(),
                });
            }
            if let Some(fm) = spec.followup_mins {
                checks.push(ConstraintCheck {
                    label: followup_check_label(lang, fm),
                    satisfied: followup_slot.is_some(),
                });
            }
            let tier = if !clash
                && (spec.prep_mins.is_none() || prep_slot.is_some())
                && (spec.followup_mins.is_none() || followup_slot.is_some())
            {
                CandidateTier::Perfect
            } else {
                CandidateTier::Good
            };
            let mut out = vec![SlotCandidate {
                id: 0,
                date: target_day,
                start_min: exact_start,
                end_min,
                prep_slot,
                followup_slot,
                tier,
                checks,
            }];
            if !clash {
                return out;
            }
            // 若精确点冲突，顺手在同一天再找最多 2 个最近空闲时段供备选
            let extras = scan_day_slots(
                target_day,
                &busy,
                dur,
                8 * 60,
                21 * 60,
                if target_day == today { now_mins } else { 0 },
                spec,
                target_day,
                lang,
                2,
            );
            for mut c in extras {
                if c.start_min != exact_start {
                    c.id = out.len();
                    out.push(c);
                }
            }
            return out;
        }
    }

    // 模糊时段 / 软约束全周寻位求解
    let mut results: Vec<SlotCandidate> = Vec::new();
    for &day in &scan_days {
        let day_match = spec.date.map_or(true, |d| d == day);
        if !day_match && !spec.day_soft {
            continue;
        }
        let busy = day_busy_intervals(events, day);
        let min_start = if day == today {
            ((now_mins + 29) / 30) * 30
        } else {
            8 * 60
        }
        .max(8 * 60);

        let (scan_start, scan_end) = match spec.time {
            Some(TimeConstraint::Window {
                start_min, end_min, ..
            }) if !spec.time_soft => (start_min.max(min_start), end_min),
            Some(TimeConstraint::Exact(exact)) if !spec.time_soft => {
                (exact.saturating_sub(30).max(min_start), (exact + dur + 30).min(22 * 60))
            }
            _ => (min_start, 21 * 60),
        };

        let per_day_limit = if day_match { 3 } else { 2 };
        let day_cands = scan_day_slots(
            day,
            &busy,
            dur,
            scan_start,
            scan_end,
            min_start,
            spec,
            target_day,
            lang,
            per_day_limit,
        );
        results.extend(day_cands);
    }

    results.sort_by_key(|c| (c.tier, c.date, c.start_min));
    results.truncate(10);
    for (idx, c) in results.iter_mut().enumerate() {
        c.id = idx;
    }
    results
}

#[allow(clippy::too_many_arguments)]
fn scan_day_slots(
    day: NaiveDate,
    busy: &[(u16, u16)],
    dur: u16,
    scan_start: u16,
    scan_end: u16,
    min_start: u16,
    spec: &ParsedSchedule,
    target_day: NaiveDate,
    lang: AppLang,
    max_per_day: usize,
) -> Vec<SlotCandidate> {
    let mut picked: Vec<SlotCandidate> = Vec::new();
    let mut cursor = scan_start.max(min_start);
    // 对齐到 30 分钟步长，视觉清爽不杂乱
    if cursor % 30 != 0 {
        cursor = ((cursor + 29) / 30) * 30;
    }

    while cursor + dur <= scan_end && picked.len() < max_per_day {
        let end_min = cursor + dur;
        if !has_conflict(busy, cursor, end_min) {
            // 避免同一天给出紧贴重叠的碎片备选（至少错开 30m 或不重叠）
            let overlaps_picked = picked
                .iter()
                .any(|p| cursor < p.end_min && end_min > p.start_min);
            if !overlaps_picked {
                let day_ok = spec.date.map_or(true, |d| d == day);
                let time_ok = match spec.time {
                    Some(TimeConstraint::Window {
                        start_min, end_min: we, ..
                    }) => cursor >= start_min && end_min <= we,
                    Some(TimeConstraint::Exact(ex)) => cursor == ex,
                    None => true,
                };
                let prep_slot = spec.prep_mins.and_then(|pm| find_prep_slot(busy, cursor, pm));
                let followup_slot = spec
                    .followup_mins
                    .and_then(|fm| find_followup_slot(busy, end_min, fm));
                let prep_ok = spec.prep_mins.is_none() || prep_slot.is_some();
                let fu_ok = spec.followup_mins.is_none() || followup_slot.is_some();

                let mut miss_count = 0usize;
                if !day_ok {
                    miss_count += 1;
                }
                if !time_ok {
                    miss_count += 1;
                }
                if !prep_ok {
                    miss_count += 1;
                }
                if !fu_ok {
                    miss_count += 1;
                }

                let tier = match miss_count {
                    0 => CandidateTier::Perfect,
                    1 => CandidateTier::Good,
                    _ => CandidateTier::Fallback,
                };

                let mut checks: Vec<ConstraintCheck> = Vec::new();
                if let Some(td) = spec.date {
                    checks.push(ConstraintCheck {
                        label: weekday_short(td, lang).to_string(),
                        satisfied: day_ok,
                    });
                }
                match spec.time {
                    Some(TimeConstraint::Window { kind, .. }) => {
                        checks.push(ConstraintCheck {
                            label: kind.label(lang).to_string(),
                            satisfied: time_ok,
                        });
                    }
                    Some(TimeConstraint::Exact(ex)) => {
                        checks.push(ConstraintCheck {
                            label: format_minutes(ex),
                            satisfied: time_ok,
                        });
                    }
                    None => {}
                }
                checks.push(ConstraintCheck {
                    label: format_duration_short(dur),
                    satisfied: true,
                });
                if let Some(pm) = spec.prep_mins {
                    checks.push(ConstraintCheck {
                        label: prep_check_label(lang, pm),
                        satisfied: prep_ok,
                    });
                }
                if let Some(fm) = spec.followup_mins {
                    checks.push(ConstraintCheck {
                        label: followup_check_label(lang, fm),
                        satisfied: fu_ok,
                    });
                }

                let _ = target_day;
                picked.push(SlotCandidate {
                    id: 0,
                    date: day,
                    start_min: cursor,
                    end_min,
                    prep_slot,
                    followup_slot,
                    tier,
                    checks,
                });
                cursor = end_min + 30;
                continue;
            }
        }
        cursor += 30;
    }
    picked
}

fn prep_check_label(lang: AppLang, mins: u16) -> String {
    match lang {
        AppLang::Zh => format!("{} 准备", format_duration_short(mins)),
        AppLang::Ja => format!("{} 準備", format_duration_short(mins)),
    }
}

fn followup_check_label(lang: AppLang, mins: u16) -> String {
    match lang {
        AppLang::Zh => format!("{} 收尾", format_duration_short(mins)),
        AppLang::Ja => format!("{} 振り返り", format_duration_short(mins)),
    }
}

fn day_busy_intervals(events: &[CalendarEvent], day: NaiveDate) -> Vec<(u16, u16)> {
    let mut intervals: Vec<(u16, u16)> = layout_day_timed(events, day, false)
        .into_iter()
        .filter_map(|b| match b.kind {
            GridBlockKind::Event { event } => Some((event.start_min, event.end_min)),
            GridBlockKind::Cluster { .. } => None,
        })
        .collect();
    intervals.sort_by_key(|&(s, e)| (s, e));
    intervals
}

fn has_conflict(busy: &[(u16, u16)], start: u16, end: u16) -> bool {
    busy.iter().any(|&(bs, be)| start < be && end > bs)
}

/// 优先紧贴主日程之前放置准备块；如紧挨处被已有日程占用，则自动向前跳过寻找最近空档（复刻视频 `f_44`）。
fn find_prep_slot(busy: &[(u16, u16)], main_start: u16, prep_mins: u16) -> Option<(u16, u16)> {
    if main_start < prep_mins + 7 * 60 {
        return None;
    }
    let mut candidate_end = main_start;
    let earliest = main_start.saturating_sub(180).max(7 * 60);
    while candidate_end >= earliest + prep_mins {
        let candidate_start = candidate_end - prep_mins;
        if !has_conflict(busy, candidate_start, candidate_end) {
            return Some((candidate_start, candidate_end));
        }
        // 跳到挡路的那个事件之前再试
        if let Some(&(bs, _)) = busy
            .iter()
            .filter(|&&(bs, be)| candidate_start < be && candidate_end > bs)
            .min_by_key(|&&(bs, _)| bs)
        {
            if bs < candidate_end {
                candidate_end = bs;
                continue;
            }
        }
        candidate_end = candidate_end.saturating_sub(15);
    }
    None
}

/// 优先紧贴主日程之后放置收尾块；若紧挨处有冲突，向后跳过寻找最近空档。
fn find_followup_slot(busy: &[(u16, u16)], main_end: u16, fu_mins: u16) -> Option<(u16, u16)> {
    let latest = (main_end + 180).min(23 * 60);
    let mut candidate_start = main_end;
    while candidate_start + fu_mins <= latest {
        let candidate_end = candidate_start + fu_mins;
        if !has_conflict(busy, candidate_start, candidate_end) {
            return Some((candidate_start, candidate_end));
        }
        if let Some(&(_, be)) = busy
            .iter()
            .filter(|&&(bs, be)| candidate_start < be && candidate_end > bs)
            .max_by_key(|&&(_, be)| be)
        {
            if be > candidate_start {
                candidate_start = be;
                continue;
            }
        }
        candidate_start += 15;
    }
    None
}

// ───────────────────────── 内部解析辅助函数 ─────────────────────────

fn replace_once(s: &mut String, pat: &str) -> bool {
    if let Some(pos) = s.find(pat) {
        s.replace_range(pos..pos + pat.len(), " ");
        true
    } else {
        false
    }
}

fn replace_ci(s: &mut String, pat_lower: &str) -> Option<String> {
    let lower = s.to_lowercase();
    if let Some(pos) = lower.find(pat_lower) {
        // 确保 ASCII 边界安全
        if s.is_char_boundary(pos) && s.is_char_boundary(pos + pat_lower.len()) {
            let matched = s[pos..pos + pat_lower.len()].to_string();
            s.replace_range(pos..pos + pat_lower.len(), " ");
            return Some(matched);
        }
    }
    None
}

fn extract_recurrence(work: &mut String, tokens: &mut Vec<NlToken>) -> Recurrence {
    let rules: [(&str, Recurrence); 12] = [
        ("工作日", Recurrence::Weekdays),
        ("每天", Recurrence::Daily),
        ("每周", Recurrence::Weekly),
        ("每月", Recurrence::Monthly),
        ("平日", Recurrence::Weekdays),
        ("毎日", Recurrence::Daily),
        ("毎週", Recurrence::Weekly),
        ("毎月", Recurrence::Monthly),
        ("weekdays", Recurrence::Weekdays),
        ("daily", Recurrence::Daily),
        ("weekly", Recurrence::Weekly),
        ("monthly", Recurrence::Monthly),
    ];
    for (kw, rec) in rules {
        if let Some(m) = replace_ci(work, kw) {
            tokens.push(NlToken {
                kind: NlTokenKind::Recurrence,
                text: m,
            });
            return rec;
        }
    }
    Recurrence::None
}

fn extract_buffer_mins(
    work: &mut String,
    keywords: &[&str],
    prefixes: &[&str],
    kind: NlTokenKind,
    tokens: &mut Vec<NlToken>,
) -> Option<u16> {
    // 匹配形如 `提前30分钟准备`、`30分钟准备`、`30m prep`、`30 min follow-up`、`留30分钟收尾`
    let candidates: [(u16, &[&str]); 4] = [
        (15, &["15分钟", "15分", "15m", "15 min", "15 minutes"]),
        (30, &["30分钟", "30分", "半小时", "30m", "30 min", "30 minutes"]),
        (45, &["45分钟", "45分", "45m", "45 min", "45 minutes"]),
        (60, &["60分钟", "1小时", "1時間", "60m", "1h", "1 hour"]),
    ];

    let lower = work.to_lowercase();
    for kw in keywords {
        if lower.contains(kw) {
            for (mins, dur_strs) in candidates {
                for ds in dur_strs {
                    // 优先匹配带前缀的更长短语（如 `提前30分钟准备`、`留30分钟收尾`），避免残留前缀字
                    let mut patterns: Vec<String> = Vec::with_capacity(prefixes.len() * 2 + 5);
                    for p in prefixes {
                        patterns.push(format!("{p}{ds}{kw}"));
                        patterns.push(format!("{p}{ds} {kw}"));
                    }
                    patterns.push(format!("{ds}{kw}"));
                    patterns.push(format!("{ds} {kw}"));
                    patterns.push(format!("{ds} to {kw}"));
                    patterns.push(format!("{kw}{ds}"));
                    patterns.push(format!("{kw} {ds}"));
                    for pat in patterns {
                        if let Some(matched) = replace_ci(work, &pat.to_lowercase()) {
                            tokens.push(NlToken {
                                kind,
                                text: matched,
                            });
                            return Some(mins);
                        }
                    }
                }
            }
        }
    }
    None
}

fn next_weekday(today: NaiveDate, target: Weekday, force_next_week: bool) -> NaiveDate {
    let cur = today.weekday().num_days_from_monday() as i64;
    let dst = target.num_days_from_monday() as i64;
    if force_next_week {
        let days_to_next_mon = 7 - cur;
        today + Duration::days(days_to_next_mon + dst)
    } else {
        let mut diff = dst - cur;
        if diff < 0 {
            diff += 7;
        }
        today + Duration::days(diff)
    }
}

fn extract_date(work: &mut String, today: NaiveDate, tokens: &mut Vec<NlToken>) -> Option<NaiveDate> {
    // 1. 相对日期关键词
    let rels: [(&str, i64); 12] = [
        ("大后天", 3),
        ("后天", 2),
        ("明天", 1),
        ("明早", 1),
        ("今晚", 0),
        ("今天", 0),
        ("明後日", 2),
        ("明日", 1),
        ("今日", 0),
        ("tomorrow", 1),
        ("today", 0),
        ("tonight", 0),
    ];
    for (kw, off) in rels {
        if kw == "明早" && work.contains("明早") {
            // 明早拆出“明天”，保留“早”给时段解析
            if let Some(pos) = work.find("明早") {
                work.replace_range(pos..pos + "明早".len(), " 早上 ");
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: "明天".to_string(),
                });
                return Some(today + Duration::days(1));
            }
        } else if kw == "今晚" && work.contains("今晚") {
            if let Some(pos) = work.find("今晚") {
                work.replace_range(pos..pos + "今晚".len(), " 晚上 ");
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: "今天".to_string(),
                });
                return Some(today);
            }
        } else if let Some(m) = replace_ci(work, kw) {
            tokens.push(NlToken {
                kind: NlTokenKind::Day,
                text: m,
            });
            return Some(today + Duration::days(off));
        }
    }

    // 2. 中文星期（含下周/本周/尽量周）
    let zh_days: [(&str, Weekday); 8] = [
        ("一", Weekday::Mon),
        ("二", Weekday::Tue),
        ("三", Weekday::Wed),
        ("四", Weekday::Thu),
        ("五", Weekday::Fri),
        ("六", Weekday::Sat),
        ("日", Weekday::Sun),
        ("天", Weekday::Sun),
    ];
    for (prefix, next_wk) in [
        ("下周", true),
        ("下星期", true),
        ("下礼拜", true),
        ("本周", false),
        ("这周", false),
        ("周", false),
        ("星期", false),
        ("礼拜", false),
    ] {
        for (d_str, wd) in zh_days {
            let pat = format!("{prefix}{d_str}");
            if replace_once(work, &pat) {
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: pat,
                });
                return Some(next_weekday(today, wd, next_wk));
            }
        }
    }

    // 3. 日语星期
    let ja_days: [(&str, Weekday); 7] = [
        ("月", Weekday::Mon),
        ("火", Weekday::Tue),
        ("水", Weekday::Wed),
        ("木", Weekday::Thu),
        ("金", Weekday::Fri),
        ("土", Weekday::Sat),
        ("日", Weekday::Sun),
    ];
    for (prefix, next_wk) in [("来週", true), ("今週", false), ("", false)] {
        for suffix in ["曜日", "曜"] {
            for (d_str, wd) in ja_days {
                let pat = format!("{prefix}{d_str}{suffix}");
                if replace_once(work, &pat) {
                    tokens.push(NlToken {
                        kind: NlTokenKind::Day,
                        text: pat,
                    });
                    return Some(next_weekday(today, wd, next_wk));
                }
            }
        }
    }

    // 4. 英文星期
    let en_days: [(&str, Weekday); 14] = [
        ("monday", Weekday::Mon),
        ("tuesday", Weekday::Tue),
        ("wednesday", Weekday::Wed),
        ("thursday", Weekday::Thu),
        ("friday", Weekday::Fri),
        ("saturday", Weekday::Sat),
        ("sunday", Weekday::Sun),
        ("mon", Weekday::Mon),
        ("tue", Weekday::Tue),
        ("wed", Weekday::Wed),
        ("thu", Weekday::Thu),
        ("fri", Weekday::Fri),
        ("sat", Weekday::Sat),
        ("sun", Weekday::Sun),
    ];
    for (kw, wd) in en_days {
        for pref in ["next ", "on ", ""] {
            let pat = format!("{pref}{kw}");
            if let Some(m) = replace_ci(work, &pat) {
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: m.trim().to_string(),
                });
                return Some(next_weekday(today, wd, pref == "next "));
            }
        }
    }

    // 5. 显式月日 `12月25日` / `12月25号` / `12/25`
    if let Some((m, d, matched)) = find_month_day(work) {
        let mut year = today.year();
        if let Some(mut cand) = NaiveDate::from_ymd_opt(year, m, d) {
            if cand < today - Duration::days(30) {
                year += 1;
                if let Some(next_y) = NaiveDate::from_ymd_opt(year, m, d) {
                    cand = next_y;
                }
            }
            replace_once(work, &matched);
            tokens.push(NlToken {
                kind: NlTokenKind::Day,
                text: matched,
            });
            return Some(cand);
        }
    }

    None
}

fn find_month_day(s: &str) -> Option<(u32, u32, String)> {
    // 匹配 `M月D日` / `M月D号` / `M月D`
    if let Some(m_idx) = s.find('月') {
        let before = &s[..m_idx];
        let m_digits: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let after = &s[m_idx + '月'.len_utf8()..];
        let d_digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !m_digits.is_empty() && !d_digits.is_empty() {
            let month: u32 = m_digits.parse().ok()?;
            let day: u32 = d_digits.parse().ok()?;
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                let tail = &after[d_digits.len()..];
                let suffix = if tail.starts_with('日') {
                    "日"
                } else if tail.starts_with('号') {
                    "号"
                } else {
                    ""
                };
                return Some((month, day, format!("{m_digits}月{d_digits}{suffix}")));
            }
        }
    }
    // 匹配 `M/D`
    for (idx, ch) in s.char_indices() {
        if ch == '/' {
            let before = &s[..idx];
            let m_digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let after = &s[idx + 1..];
            let d_digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !m_digits.is_empty() && !d_digits.is_empty() {
                let month: u32 = m_digits.parse().ok()?;
                let day: u32 = d_digits.parse().ok()?;
                if (1..=12).contains(&month) && (1..=31).contains(&day) {
                    return Some((month, day, format!("{m_digits}/{d_digits}")));
                }
            }
        }
    }
    None
}

fn extract_time(
    work: &mut String,
    tokens: &mut Vec<NlToken>,
) -> (Option<TimeConstraint>, Option<u16>) {
    // 1. 先检查时段修饰词（上午/下午/晚上/午前/午後）以便校正 12 小时制点钟
    let mut period: Option<(PeriodKind, String)> = None;
    let period_table: [(&str, PeriodKind); 16] = [
        ("in the morning", PeriodKind::Morning),
        ("in the afternoon", PeriodKind::Afternoon),
        ("in the evening", PeriodKind::Evening),
        ("morning", PeriodKind::Morning),
        ("afternoon", PeriodKind::Afternoon),
        ("evening", PeriodKind::Evening),
        ("清晨", PeriodKind::EarlyMorning),
        ("早上", PeriodKind::EarlyMorning),
        ("上午", PeriodKind::Morning),
        ("中午", PeriodKind::Noon),
        ("下午", PeriodKind::Afternoon),
        ("傍晚", PeriodKind::Evening),
        ("晚上", PeriodKind::Evening),
        ("午前", PeriodKind::Morning),
        ("午後", PeriodKind::Afternoon),
        ("夜", PeriodKind::Evening),
    ];
    for (kw, kind) in period_table {
        if let Some(m) = replace_ci(work, kw) {
            period = Some((kind, m));
            break;
        }
    }

    let is_pm = matches!(
        period.as_ref().map(|(k, _)| *k),
        Some(PeriodKind::Afternoon | PeriodKind::Evening)
    );

    // 2. 检查精确范围 `14:00-15:30` / `10:00~11:30`
    if let Some((s_min, e_min, matched)) = find_colon_time_range(work, is_pm) {
        replace_once(work, &matched);
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: matched,
        });
        let dur = e_min.saturating_sub(s_min);
        return (Some(TimeConstraint::Exact(s_min)), (dur >= 15).then_some(dur));
    }

    // 3. 检查单个冒号时刻 `14:30` / `9:00`
    if let Some((s_min, matched)) = find_single_colon_time(work, is_pm) {
        replace_once(work, &matched);
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: matched,
        });
        return (Some(TimeConstraint::Exact(s_min)), None);
    }

    // 4. 检查中文/日语点钟：`3点半` / `15点` / `十点` / `14時30分` / `3pm`
    if let Some((s_min, matched)) = find_spoken_time(work, is_pm) {
        replace_once(work, &matched);
        let label = match &period {
            Some((_, p_txt)) => format!("{p_txt}{matched}"),
            None => matched,
        };
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: label,
        });
        return (Some(TimeConstraint::Exact(s_min)), None);
    }

    // 5. 无精确时刻，则按模糊时段窗口返回（触发智能寻位）
    if let Some((kind, p_txt)) = period {
        let (ws, we) = kind.window();
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: p_txt,
        });
        return (
            Some(TimeConstraint::Window {
                start_min: ws,
                end_min: we,
                kind,
            }),
            None,
        );
    }

    (None, None)
}

fn adjust_12h(mut h: u16, is_pm: bool) -> u16 {
    if is_pm && h >= 1 && h <= 11 {
        h += 12;
    }
    h.min(23)
}

fn find_colon_time_range(s: &str, is_pm: bool) -> Option<(u16, u16, String)> {
    for sep in ['-', '~', '～', '到', '至'] {
        if let Some(pos) = s.find(sep) {
            let left = &s[..pos];
            let right = &s[pos + sep.len_utf8()..];
            let (ls, ltxt) = find_trailing_colon_time(left, is_pm)?;
            let (rs, rtxt) = find_leading_colon_time(right, is_pm || ls >= 12 * 60)?;
            if rs > ls {
                return Some((ls, rs, format!("{ltxt}{sep}{rtxt}")));
            }
        }
    }
    None
}

fn find_trailing_colon_time(s: &str, is_pm: bool) -> Option<(u16, String)> {
    let trimmed = s.trim_end();
    let colon = trimmed.rfind(|c| c == ':' || c == '：')?;
    let before = &trimmed[..colon];
    let h_str: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let after = &trimmed[colon + trimmed[colon..].chars().next()?.len_utf8()..];
    if h_str.is_empty() || after.len() < 2 || !after.chars().take(2).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let m_str = &after[..2];
    if after.len() > 2 {
        return None;
    }
    let h: u16 = h_str.parse().ok()?;
    let m: u16 = m_str.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    let sep = trimmed[colon..].chars().next()?;
    Some((adjust_12h(h, is_pm) * 60 + m, format!("{h_str}{sep}{m_str}")))
}

fn find_leading_colon_time(s: &str, is_pm: bool) -> Option<(u16, String)> {
    let trimmed = s.trim_start();
    let h_str: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if h_str.is_empty() {
        return None;
    }
    let rest = &trimmed[h_str.len()..];
    let sep = rest.chars().next()?;
    if sep != ':' && sep != '：' {
        return None;
    }
    let after = &rest[sep.len_utf8()..];
    let m_str: String = after.chars().take(2).collect();
    if m_str.len() < 2 || !m_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let h: u16 = h_str.parse().ok()?;
    let m: u16 = m_str.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some((adjust_12h(h, is_pm) * 60 + m, format!("{h_str}{sep}{m_str}")))
}

fn find_single_colon_time(s: &str, is_pm: bool) -> Option<(u16, String)> {
    for (idx, ch) in s.char_indices() {
        if ch == ':' || ch == '：' {
            let before = &s[..idx];
            let h_str: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let after = &s[idx + ch.len_utf8()..];
            let m_str: String = after.chars().take(2).collect();
            if !h_str.is_empty()
                && m_str.len() == 2
                && m_str.chars().all(|c| c.is_ascii_digit())
            {
                let h: u16 = h_str.parse().ok()?;
                let m: u16 = m_str.parse().ok()?;
                if h <= 23 && m <= 59 {
                    return Some((adjust_12h(h, is_pm) * 60 + m, format!("{h_str}{ch}{m_str}")));
                }
            }
        }
    }
    None
}

fn find_spoken_time(s: &str, is_pm: bool) -> Option<(u16, String)> {
    // 匹配 `14点30` / `3点半` / `9点` / `15時30分` / `10時`
    for unit in ['点', '時'] {
        if let Some(pos) = s.find(unit) {
            let before = &s[..pos];
            let h_digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let (h_opt, h_raw) = if !h_digits.is_empty() {
                (h_digits.parse::<u16>().ok(), h_digits)
            } else {
                parse_trailing_zh_hour(before)
            };
            if let Some(h) = h_opt.filter(|&h| h <= 23) {
                let after = &s[pos + unit.len_utf8()..];
                let (m, m_raw) = if after.starts_with('半') {
                    (30_u16, "半".to_string())
                } else {
                    let md: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if !md.is_empty() {
                        let mv: u16 = md.parse().unwrap_or(0).min(59);
                        let tail = &after[md.len()..];
                        let f = if tail.starts_with('分') { "分" } else { "" };
                        (mv, format!("{md}{f}"))
                    } else {
                        (0, String::new())
                    }
                };
                return Some((
                    adjust_12h(h, is_pm) * 60 + m,
                    format!("{h_raw}{unit}{m_raw}"),
                ));
            }
        }
    }
    // 英文 `3pm` / `9am`
    let lower = s.to_lowercase();
    for (suffix, pm) in [("pm", true), ("am", false)] {
        if let Some(pos) = lower.find(suffix) {
            let before = &s[..pos];
            let digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if !digits.is_empty() {
                if let Ok(h) = digits.parse::<u16>() {
                    if (1..=12).contains(&h) {
                        let adj = if pm {
                            if h == 12 { 12 } else { h + 12 }
                        } else if h == 12 {
                            0
                        } else {
                            h
                        };
                        let raw_suffix = &s[pos..pos + 2];
                        return Some((adj * 60, format!("{digits}{raw_suffix}")));
                    }
                }
            }
        }
    }
    None
}

fn parse_trailing_zh_hour(before: &str) -> (Option<u16>, String) {
    let pairs: [(&str, u16); 13] = [
        ("十二", 12),
        ("十一", 11),
        ("十", 10),
        ("九", 9),
        ("八", 8),
        ("七", 7),
        ("六", 6),
        ("五", 5),
        ("四", 4),
        ("三", 3),
        ("两", 2),
        ("二", 2),
        ("一", 1),
    ];
    for (w, v) in pairs {
        if before.ends_with(w) {
            return (Some(v), w.to_string());
        }
    }
    (None, String::new())
}

fn extract_duration(work: &mut String, tokens: &mut Vec<NlToken>) -> Option<u16> {
    let presets: [(&str, u16); 25] = [
        ("一个半小时", 90),
        ("1个半小时", 90),
        ("1.5小时", 90),
        ("1.5時間", 90),
        ("1.5h", 90),
        ("1h30m", 90),
        ("半小时", 30),
        ("半个小时", 30),
        ("半時間", 30),
        ("两个小时", 120),
        ("两小时", 120),
        ("2个小时", 120),
        ("2小时", 120),
        ("2時間", 120),
        ("2 hours", 120),
        ("2h", 120),
        ("三个小时", 180),
        ("3小时", 180),
        ("3時間", 180),
        ("3h", 180),
        ("一个小时", 60),
        ("一小时", 60),
        ("1小时", 60),
        ("1時間", 60),
        ("an hour", 60),
    ];
    for (pat, mins) in presets {
        if let Some(m) = replace_ci(work, pat) {
            tokens.push(NlToken {
                kind: NlTokenKind::Duration,
                text: m,
            });
            return Some(mins);
        }
    }
    for (pat, mins) in [
        ("1 hour", 60),
        ("1h", 60),
        ("90分钟", 90),
        ("90分", 90),
        ("90m", 90),
        ("45分钟", 45),
        ("45分", 45),
        ("45m", 45),
        ("30分钟", 30),
        ("30分", 30),
        ("30m", 30),
        ("15分钟", 15),
        ("15分", 15),
        ("15m", 15),
    ] {
        if let Some(m) = replace_ci(work, pat) {
            tokens.push(NlToken {
                kind: NlTokenKind::Duration,
                text: m,
            });
            return Some(mins);
        }
    }
    None
}

fn clean_title(s: &str) -> String {
    let mut cleaned = s.to_string();
    for filler in [
        "尽量", "最好", "できれば", "ideally", "大约", "左右", "提前", "，", ",", "。",
    ] {
        cleaned = cleaned.replace(filler, " ");
    }
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn infer_color(title: &str) -> CalendarColor {
    let low = title.to_lowercase();
    if low.contains("跑")
        || low.contains("健身")
        || low.contains("瑜伽")
        || low.contains("游泳")
        || low.contains("运动")
        || low.contains("gym")
        || low.contains("run")
    {
        CalendarColor::Mint
    } else if low.contains("聚餐")
        || low.contains("晚餐")
        || low.contains("午餐")
        || low.contains("家庭")
        || low.contains("牙科")
        || low.contains("lunch")
        || low.contains("dinner")
    {
        CalendarColor::Lavender
    } else if low.contains("学习") || low.contains("阅读") || low.contains("课") || low.contains("study") {
        CalendarColor::Sky
    } else {
        CalendarColor::Amber
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_ev(id: &str, day: NaiveDate, s: u16, e: u16) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: id.into(),
            notes: String::new(),
            start_date: day,
            end_date: day,
            all_day: false,
            start_min: s,
            end_min: e,
            color: CalendarColor::Mint,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
        }
    }

    #[test]
    fn parses_chinese_fuzzy_with_prep_and_followup() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(); // Monday
        let parsed = parse_nl_schedule(
            "周二上午 粗剪评审 1小时 提前30分钟准备 留30分钟收尾",
            today,
            AppLang::Zh,
        );
        assert_eq!(parsed.title, "粗剪评审");
        assert_eq!(parsed.date, Some(NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()));
        assert!(matches!(
            parsed.time,
            Some(TimeConstraint::Window {
                kind: PeriodKind::Morning,
                ..
            })
        ));
        assert_eq!(parsed.duration_mins, 60);
        assert_eq!(parsed.prep_mins, Some(30));
        assert_eq!(parsed.followup_mins, Some(30));
    }

    #[test]
    fn parses_exact_japanese_schedule() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let parsed = parse_nl_schedule("明日 午後3時 デザインレビュー 1.5時間", today, AppLang::Ja);
        assert_eq!(parsed.title, "デザインレビュー");
        assert_eq!(parsed.date, Some(NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()));
        assert_eq!(parsed.time, Some(TimeConstraint::Exact(15 * 60)));
        assert_eq!(parsed.duration_mins, 90);
        assert!(parsed.is_exact_single());
    }

    #[test]
    fn solver_relaxes_soft_constraints_and_places_prep_around_busy_block() {
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let tue = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let wed = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let days = vec![mon, tue, wed];
        // Tue 09:00-10:00 有一场 Check-in，主日程落 10:00-11:00 时，准备块应自动跳到 08:30-09:00
        let busy = vec![mk_ev("checkin", tue, 9 * 60, 10 * 60)];
        let mut parsed = parse_nl_schedule("周二上午 粗剪评审 1小时 提前30分钟准备", mon, AppLang::Zh);
        let strict = solve_candidates(&parsed, &days, &busy, mon, 8 * 60, AppLang::Zh);
        assert!(!strict.is_empty());
        assert!(strict.iter().all(|c| c.date == tue));
        let ten_slot = strict.iter().find(|c| c.start_min == 10 * 60).unwrap();
        assert_eq!(ten_slot.prep_slot, Some((8 * 60 + 30, 9 * 60)));

        // 放宽日期与时段软约束，应搜出跨天黄/红备选
        parsed.day_soft = true;
        parsed.time_soft = true;
        let relaxed = solve_candidates(&parsed, &days, &busy, mon, 8 * 60, AppLang::Zh);
        assert!(relaxed.len() > strict.len());
        assert!(relaxed.iter().any(|c| c.date == wed));
    }
}
