use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::layout::layout_day_timed;
use crate::model::{
    AppLang, CalendarColor, CalendarEvent, MonthlyRuleMode, PrepKind, Recurrence, RecurrenceEnd,
    RecurrenceRule, format_duration_short, format_minutes, weekday_short,
};
use crate::recurrence::nth_weekday_in_month;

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

/// 自然语言识别目标类型：日程事件 或 待办事项。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NlTargetKind {
    #[default]
    Event,
    Todo,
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
    Location,
    AllDay,
    Todo,
    Priority,
    Notes,
}

/// 自然语言解析产出的结构化排期意图（同时支持日程事件与待办任务）。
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
    #[serde(default)]
    pub prep_kind: PrepKind,
    pub followup_mins: Option<u16>,
    pub recurrence: Recurrence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_rule: Option<RecurrenceRule>,
    pub color: CalendarColor,
    pub tokens: Vec<NlToken>,
    #[serde(default)]
    pub target: NlTargetKind,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub priority: Option<u8>,
    #[serde(default)]
    pub no_date: bool,
    #[serde(default)]
    pub relative_offset_mins: Option<u16>,
    #[serde(default)]
    pub has_explicit_color: bool,
}

impl ParsedSchedule {
    /// 是否是可直接回车一步创建的明确意图（精确时刻单点 / 全天日程 / 无时间或精确时刻待办）。
    pub fn is_exact_single(&self) -> bool {
        match self.target {
            NlTargetKind::Todo => {
                self.time.is_none()
                    || (matches!(self.time, Some(TimeConstraint::Exact(_)))
                        && !self.day_soft
                        && !self.time_soft)
            }
            NlTargetKind::Event => {
                (self.all_day && !self.day_soft)
                    || (matches!(self.time, Some(TimeConstraint::Exact(_)))
                        && !self.day_soft
                        && !self.time_soft)
            }
        }
    }

    /// 将解析出的地点与备注合成为干净的多行备注文本。
    pub fn composed_notes(&self, lang: AppLang) -> String {
        let loc_line = self
            .location
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|loc| match lang {
                AppLang::Zh => format!("地点：{loc}"),
                AppLang::Ja => format!("場所：{loc}"),
            });
        let extra = self.notes.trim();
        match (loc_line, extra.is_empty()) {
            (Some(l), true) => l,
            (Some(l), false) => format!("{l}\n{extra}"),
            (None, true) => String::new(),
            (None, false) => extra.to_string(),
        }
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

/// 0ms 纯本地中/日/英自然语言日程解析器（向后兼容默认基准时刻 09:00）。
pub fn parse_nl_schedule(input: &str, today: NaiveDate, lang: AppLang) -> ParsedSchedule {
    parse_nl_schedule_at(input, today, 9 * 60, lang)
}

/// 0ms 纯本地中/日/英自然语言日程与待办解析器（传入当前分钟数以精确解析「30分钟后」等相对时刻）。
pub fn parse_nl_schedule_at(
    input: &str,
    today: NaiveDate,
    now_mins: u16,
    lang: AppLang,
) -> ParsedSchedule {
    let raw = input.trim();
    let mut work = raw.to_string();
    let mut tokens: Vec<NlToken> = Vec::new();

    // 0. 显式备注尾段（先抽取，避免备注文本中的数字/词被误识别为时间或日期）
    let notes = extract_notes(&mut work, &mut tokens);

    // 1. 检测整体或局部软偏好词（尽量 / 最好 / できれば / ideally）
    let has_ideally = find_ascii_ci_from(&work, "ideally ", 0).is_some();
    let has_soft_day_cue = (work.contains("尽量")
        && (work.contains("尽量周")
            || work.contains("尽量下周")
            || work.contains("尽量星期")
            || work.contains("尽量明")
            || work.contains("尽量今")
            || work.contains("尽量后天")))
        || (work.contains("最好")
            && (work.contains("最好周")
                || work.contains("最好下周")
                || work.contains("最好明")))
        || (work.contains("できれば")
            && (work.contains("できれば月")
                || work.contains("できれば火")
                || work.contains("できれば水")
                || work.contains("できれば木")
                || work.contains("できれば金")
                || work.contains("できれば土")
                || work.contains("できれば日")
                || work.contains("できれば来週")
                || work.contains("できれば明日")))
        || (has_ideally
            && (find_ascii_ci_from(&work, "ideally mon", 0).is_some()
                || find_ascii_ci_from(&work, "ideally tue", 0).is_some()
                || find_ascii_ci_from(&work, "ideally wed", 0).is_some()
                || find_ascii_ci_from(&work, "ideally thu", 0).is_some()
                || find_ascii_ci_from(&work, "ideally fri", 0).is_some()
                || find_ascii_ci_from(&work, "ideally sat", 0).is_some()
                || find_ascii_ci_from(&work, "ideally sun", 0).is_some()));
    let has_soft_time_cue = (work.contains("尽量")
        && (work.contains("尽量上午")
            || work.contains("尽量下午")
            || work.contains("尽量早上")
            || work.contains("尽量晚上")))
        || (work.contains("最好")
            && (work.contains("最好上午")
                || work.contains("最好下午")
                || work.contains("最好早上")
                || work.contains("最好晚上")))
        || (work.contains("できれば")
            && (work.contains("できれば午前")
                || work.contains("できれば午後")
                || work.contains("できれば朝")
                || work.contains("できれば夜")))
        || (has_ideally
            && (find_ascii_ci_from(&work, "ideally in the", 0).is_some()
                || find_ascii_ci_from(&work, "ideally morning", 0).is_some()
                || find_ascii_ci_from(&work, "ideally afternoon", 0).is_some()
                || find_ascii_ci_from(&work, "ideally evening", 0).is_some()));

    // 2. 待办意图 / 优先级 / 颜色标签 / 无日期
    let mut is_todo = extract_todo_intent(&mut work, &mut tokens);
    let priority = extract_priority(&mut work, &mut tokens);
    let explicit_color = extract_color_tag(&mut work);
    let no_date = extract_no_date(&mut work, &mut tokens);
    if priority.is_some() || no_date {
        is_todo = true;
    }

    // 3. 显式全天标记（全天 / 整天 / all day / 終日）
    let explicit_all_day = extract_all_day_cue(&mut work, &mut tokens);

    // 4. 重复规则（支持每年 / 间隔 / 多选星期 / 月度第 N 个周几 / 结束条件，保留对应基准日期）
    let (recurrence, recurrence_rule, rec_date) = extract_recurrence(&mut work, today, &mut tokens);

    // 5. 开始前行程/准备时间（支持驾车/骑行/步行/乘车/准备，先于相对时刻与主时长抽取）& 会后收尾缓冲
    let (prep_mins, prep_kind) = extract_prep_with_kind(&mut work, &mut tokens);
    let followup_mins = extract_buffer_mins(
        &mut work,
        &[
            "收尾",
            "复盘",
            "整理",
            "跟进",
            "振り返り",
            "follow-up",
            "follow up",
            "followup",
        ],
        &["会后", "後に", "留", "后"],
        NlTokenKind::FollowUp,
        &mut tokens,
    );

    // 6. 相对时刻偏移（30分钟后 / 半小时后 / 2小时后 / in 30 minutes / 30分後）
    let rel_time = extract_relative_offset(&mut work, today, now_mins, &mut tokens);

    // 7. 日期抽取（含截止后缀「前 / 截止 / 到期 / by / due」）
    let (extracted_date, deadline_cue) = if no_date {
        (None, false)
    } else {
        extract_date(&mut work, today, &mut tokens)
    };
    let date = if no_date {
        None
    } else if let Some((rel_d, _, _)) = rel_time {
        extracted_date.or(Some(rel_d))
    } else {
        extracted_date.or(rec_date)
    };

    // 8. 精确时段 / 精确时刻 / 模糊时段抽取
    let (time, range_dur, relative_offset_mins) = if let Some((_, rel_start, off_mins)) = rel_time {
        (Some(TimeConstraint::Exact(rel_start)), None, Some(off_mins))
    } else {
        let (t, rd) = extract_time(&mut work, &mut tokens);
        (t, rd, None)
    };

    // 若出现「周五前 / 明天截止 / due tomorrow」类截止语气且未指定日程时段，自然归为待办
    if deadline_cue && time.is_none() && !explicit_all_day && recurrence == Recurrence::None {
        is_todo = true;
    }

    // 9. 时长抽取
    let (duration_mins, has_explicit_duration) = if let Some(d) = range_dur {
        (d.clamp(15, 8 * 60), true)
    } else if let Some(d) = extract_duration(&mut work, &mut tokens) {
        (d.clamp(15, 8 * 60), true)
    } else {
        (60, false)
    };

    // 10. 地点抽取（在星巴克 / @星巴克 / 地点：xxx / at Starbucks）
    let location = extract_location(&mut work, &mut tokens);

    // 11. 清理残留连接词和标点得到干净标题
    let mut title = clean_title(&work);
    if title.is_empty()
        && let Some(loc) = location.as_deref() {
            title = loc.to_string();
        }

    let target = if is_todo {
        NlTargetKind::Todo
    } else {
        NlTargetKind::Event
    };

    // 仅给日期（如「12月25日派对」）且无时间/时长/软约束/缓冲块时，日程自动归为全天
    let all_day = target == NlTargetKind::Event
        && (explicit_all_day
            || (date.is_some()
                && time.is_none()
                && !has_explicit_duration
                && !has_soft_day_cue
                && prep_mins.is_none()
                && followup_mins.is_none()));

    let has_explicit_color = explicit_color.is_some();
    let color = if let Some(c) = explicit_color {
        c
    } else if target == NlTargetKind::Todo && priority == Some(2) {
        CalendarColor::Coral
    } else {
        infer_color(&title, location.as_deref())
    };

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
        prep_kind,
        followup_mins,
        recurrence,
        recurrence_rule,
        color,
        tokens,
        target,
        all_day,
        location,
        notes,
        priority,
        no_date,
        relative_offset_mins,
        has_explicit_color,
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

    // 全天日程：直接返回 1 个精确匹配候选，零冲突直接秒建
    if spec.target == NlTargetKind::Event && spec.all_day {
        let all_day_lbl = match lang {
            AppLang::Zh => "全天",
            AppLang::Ja => "終日",
        };
        return vec![SlotCandidate {
            id: 0,
            date: target_day,
            start_min: 0,
            end_min: 0,
            prep_slot: None,
            followup_slot: None,
            tier: CandidateTier::Perfect,
            checks: vec![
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
                    label: all_day_lbl.to_string(),
                    satisfied: true,
                },
            ],
        }];
    }

    // 未指定时间的待办：不进入时间网格寻位
    if spec.target == NlTargetKind::Todo && spec.time.is_none() {
        return Vec::new();
    }

    let mut scan_days: Vec<NaiveDate> = visible_days.to_vec();
    if !scan_days.contains(&target_day) {
        scan_days.insert(0, target_day);
    }

    // 精确单点模式：优先直接给出精确时段（支持深夜跨午夜至 +4:00）
    if let Some(TimeConstraint::Exact(exact_start)) = spec.time
        && !spec.day_soft && !spec.time_soft {
            let busy = day_busy_intervals(events, target_day);
            let end_min = (exact_start + dur).min(28 * 60);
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

    // 模糊时段 / 软约束全周寻位求解
    let mut results: Vec<SlotCandidate> = Vec::new();
    for &day in &scan_days {
        let day_match = spec.date.is_none_or(|d| d == day);
        if !day_match && !spec.day_soft {
            continue;
        }
        let busy = day_busy_intervals(events, day);
        let earliest_floor = match spec.time {
            Some(TimeConstraint::Window { start_min, .. }) => start_min.min(8 * 60),
            Some(TimeConstraint::Exact(exact)) => exact.min(8 * 60),
            None => 8 * 60,
        };
        let min_start = if day == today {
            (now_mins.div_ceil(30) * 30).max(earliest_floor)
        } else {
            earliest_floor
        };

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
    if !cursor.is_multiple_of(30) {
        cursor = cursor.div_ceil(30) * 30;
    }

    while cursor + dur <= scan_end && picked.len() < max_per_day {
        let end_min = cursor + dur;
        if !has_conflict(busy, cursor, end_min) {
            // 避免同一天给出紧贴重叠的碎片备选（至少错开 30m 或不重叠）
            let overlaps_picked = picked
                .iter()
                .any(|p| cursor < p.end_min && end_min > p.start_min);
            if !overlaps_picked {
                let day_ok = spec.date.is_none_or(|d| d == day);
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
        .map(|b| (b.start_min, b.end_min))
        .collect();
    intervals.sort_by_key(|&(s, e)| (s, e));
    intervals
}

fn has_conflict(busy: &[(u16, u16)], start: u16, end: u16) -> bool {
    busy.iter().any(|&(bs, be)| start < be && end > bs)
}

/// 优先紧贴主日程之前放置准备块；如紧挨处被已有日程占用，则自动向前跳过寻找最近空档（复刻视频 `f_44`）。
fn find_prep_slot(busy: &[(u16, u16)], main_start: u16, prep_mins: u16) -> Option<(u16, u16)> {
    if prep_mins == 0 || main_start < prep_mins {
        return None;
    }
    let mut candidate_end = main_start;
    let earliest = main_start.saturating_sub(180);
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
            && bs < candidate_end
        {
            candidate_end = bs;
            continue;
        }
        if candidate_end < 15 {
            break;
        }
        candidate_end -= 15;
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
            && be > candidate_start {
                candidate_start = be;
                continue;
            }
        candidate_start += 15;
    }
    None
}

// ───────────────────────── 内部解析辅助函数 ─────────────────────────

const TOKEN_SEP: &str = "\u{001F}";

fn replace_once(s: &mut String, pat: &str) -> bool {
    if let Some(pos) = s.find(pat) {
        s.replace_range(pos..pos + pat.len(), TOKEN_SEP);
        true
    } else {
        false
    }
}

#[inline]
fn has_ascii_alpha(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_alphabetic())
}

#[inline]
fn starts_with_ascii_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

#[inline]
fn ends_with_ascii_ci(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len()
        && s.as_bytes()[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

/// 零分配 ASCII 大小写不敏感子串搜索（非 ASCII 字节精确匹配，纯非 ASCII 针走 SIMD `str::find`）。
#[inline]
fn find_ascii_ci_from(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let n = needle.len();
    if n == 0 {
        return Some(from);
    }
    let h_bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    if from + n > h_bytes.len() {
        return None;
    }
    if !n_bytes.iter().any(u8::is_ascii_alphabetic) {
        return haystack[from..].find(needle).map(|rel| from + rel);
    }
    let first = n_bytes[0];
    let end_limit = h_bytes.len() - n;
    if first.is_ascii_alphabetic() {
        let first_lo = first.to_ascii_lowercase();
        let first_hi = first_lo - 32;
        let mut i = from;
        while i <= end_limit {
            let b = h_bytes[i];
            if (b == first_lo || b == first_hi)
                && h_bytes[i..i + n].eq_ignore_ascii_case(n_bytes)
            {
                return Some(i);
            }
            i += 1;
        }
    } else {
        let mut i = from;
        while i <= end_limit {
            if h_bytes[i] == first && h_bytes[i..i + n].eq_ignore_ascii_case(n_bytes) {
                return Some(i);
            }
            i += 1;
        }
    }
    None
}

#[inline]
fn find_concat2(s: &str, a: &str, b: &str) -> Option<usize> {
    if a.is_empty() {
        return s.find(b);
    }
    let mut from = 0usize;
    while let Some(rel) = s[from..].find(a) {
        let pos = from + rel;
        if s[pos + a.len()..].starts_with(b) {
            return Some(pos);
        }
        let step = s[pos..].chars().next().map_or(1, char::len_utf8);
        from = pos + step;
    }
    None
}

#[inline]
fn find_concat3(s: &str, a: &str, b: &str, c: &str) -> Option<usize> {
    if a.is_empty() {
        return find_concat2(s, b, c);
    }
    let mut from = 0usize;
    while let Some(rel) = s[from..].find(a) {
        let pos = from + rel;
        let after_a = &s[pos + a.len()..];
        if let Some(after_b) = after_a.strip_prefix(b)
            && after_b.starts_with(c) {
                return Some(pos);
            }
        let step = s[pos..].chars().next().map_or(1, char::len_utf8);
        from = pos + step;
    }
    None
}

fn replace_ci(s: &mut String, pat_lower: &str) -> Option<String> {
    if let Some(pos) = find_ascii_ci_from(s, pat_lower, 0) {
        let end = pos + pat_lower.len();
        if s.is_char_boundary(pos) && s.is_char_boundary(end) {
            let matched = s[pos..end].to_string();
            s.replace_range(pos..end, TOKEN_SEP);
            return Some(matched);
        }
    }
    None
}

fn is_ascii_word_boundary(s: &str, start: usize, end: usize) -> bool {
    let before_ok = s[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    let after_ok = s[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    before_ok && after_ok
}

fn replace_ci_word(s: &mut String, pat_lower: &str) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(pos) = find_ascii_ci_from(s, pat_lower, search_from) {
        let end = pos + pat_lower.len();
        if s.is_char_boundary(pos)
            && s.is_char_boundary(end)
            && is_ascii_word_boundary(s, pos, end)
        {
            let matched = s[pos..end].to_string();
            s.replace_range(pos..end, TOKEN_SEP);
            return Some(matched);
        }
        search_from = pos + 1;
        while search_from < s.len() && !s.is_char_boundary(search_from) {
            search_from += 1;
        }
    }
    None
}

/// 替换时间片段时同时吸收紧邻的英文介词（`at ` / `from `）与日语助词（`に` / `まで` / `の`），并写入边界哨兵。
fn replace_time_span(work: &mut String, pat: &str) -> bool {
    if pat.is_empty() {
        return false;
    }
    let mut search_from = 0usize;
    let pos = loop {
        let Some(rel) = work[search_from..].find(pat) else {
            return false;
        };
        let candidate = search_from + rel;
        let cand_end = candidate + pat.len();
        // 避免 `"2時間 午後2時"` 中的 `"2時"` 误替换前面 `"2時間"` 的前缀
        if pat.ends_with('時') && work[cand_end..].starts_with('間') {
            search_from = cand_end;
            continue;
        }
        break candidate;
    };
    let mut start = pos;
    let mut end = pos + pat.len();

    // 前置英文介词 `at ` / `from ` / 日语助词 `の`
    let before = &work[..start];
    let before_trim = before.trim_end_matches(' ');
    for pref in ["from", "at"] {
        if ends_with_ascii_ci(before_trim, pref) {
            let p_start = before_trim.len() - pref.len();
            if is_ascii_word_boundary(before_trim, p_start, before_trim.len()) {
                start = p_start;
                break;
            }
        }
    }
    if start == pos && before.ends_with('の') {
        start -= 'の'.len_utf8();
    }

    // 后置日语助词 `までに` / `まで` / `から` / `に` / 中文 `整`
    let after = &work[end..];
    for suf in ["までに", "まで", "から", "に", "整"] {
        if after.starts_with(suf) {
            end += suf.len();
            break;
        }
    }

    work.replace_range(start..end, TOKEN_SEP);
    true
}

/// 替换时长片段时同时吸收紧邻的英文介词（`for `）与日语后缀（`間` / `ほど` / `くらい` / `ぐらい`）。
fn replace_duration_span(work: &mut String, pat_lower: &str, word_bound: bool) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(pos) = find_ascii_ci_from(work, pat_lower, search_from) {
        let end0 = pos + pat_lower.len();
        if work.is_char_boundary(pos)
            && work.is_char_boundary(end0)
            && (!word_bound || is_ascii_word_boundary(work, pos, end0))
        {
            let matched = work[pos..end0].to_string();
            let mut start = pos;
            let mut end = end0;
            let before_trim = work[..start].trim_end_matches(' ');
            if ends_with_ascii_ci(before_trim, "for") {
                let p_start = before_trim.len() - 3;
                if is_ascii_word_boundary(before_trim, p_start, before_trim.len()) {
                    start = p_start;
                }
            }
            let after = &work[end..];
            for suf in ["間ほど", "間くらい", "間ぐらい", "ほど", "くらい", "ぐらい", "間"] {
                if after.starts_with(suf) {
                    end += suf.len();
                    break;
                }
            }
            work.replace_range(start..end, TOKEN_SEP);
            return Some(matched);
        }
        search_from = pos + 1;
        while search_from < work.len() && !work.is_char_boundary(search_from) {
            search_from += 1;
        }
    }
    None
}

fn extract_notes(work: &mut String, tokens: &mut Vec<NlToken>) -> String {
    if !work.contains(':') && !work.contains('：') {
        return String::new();
    }
    for cue in ["备注：", "备注:", "说明：", "说明:", "メモ：", "メモ:", "note:", "notes:"] {
        if let Some(pos) = find_ascii_ci_from(work, cue, 0)
            && work.is_char_boundary(pos) && work.is_char_boundary(pos + cue.len()) {
                let tail = work[pos + cue.len()..].trim().to_string();
                let cue_raw = work[pos..pos + cue.len()].trim_end_matches([':', '：']).to_string();
                work.truncate(pos);
                if !tail.is_empty() {
                    let preview: String = tail.chars().take(12).collect();
                    tokens.push(NlToken {
                        kind: NlTokenKind::Notes,
                        text: format!("{cue_raw} {preview}"),
                    });
                    return tail;
                }
            }
    }
    String::new()
}

fn extract_todo_intent(work: &mut String, tokens: &mut Vec<NlToken>) -> bool {
    let cjk_cues = [
        "待办事项",
        "待办清单",
        "待办",
        "代办",
        "任务",
        "提醒我",
        "提醒",
        "别忘了",
        "不要忘了",
        "记得",
        "リマインダー",
        "リマインド",
        "やること",
        "忘れずに",
        "タスク",
    ];
    for kw in cjk_cues {
        if let Some(pos) = work.find(kw) {
            let mut end = pos + kw.len();
            if let Some(ch) = work[end..].chars().next()
                && (ch == ':' || ch == '：') {
                    end += ch.len_utf8();
                }
            let matched = work[pos..pos + kw.len()].to_string();
            work.replace_range(pos..end, TOKEN_SEP);
            tokens.push(NlToken {
                kind: NlTokenKind::Todo,
                text: matched,
            });
            return true;
        }
    }

    if has_ascii_alpha(work) {
        let ascii_cues = ["remind me to", "remind me", "to-do", "todo", "task"];
        for kw in ascii_cues {
            if let Some(m) = replace_ci_word(work, kw) {
                let trimmed = work.trim_start();
                if (trimmed.starts_with(':') || trimmed.starts_with('：'))
                    && let Some(pos) = work.find([':', '：'])
                        && work[..pos].trim().is_empty() {
                            let ch_len = work[pos..].chars().next().map_or(1, char::len_utf8);
                            work.replace_range(pos..pos + ch_len, " ");
                        }
                tokens.push(NlToken {
                    kind: NlTokenKind::Todo,
                    text: m,
                });
                return true;
            }
        }
    }
    false
}

fn extract_priority(work: &mut String, tokens: &mut Vec<NlToken>) -> Option<u8> {
    let ascii = has_ascii_alpha(work);
    let exact_cues: [(&str, u8, bool); 23] = [
        ("非常紧急", 2, false),
        ("最高优先级", 2, false),
        ("高优先级", 2, false),
        ("優先度高", 2, false),
        ("紧急", 2, false),
        ("高优", 2, false),
        ("至急", 2, false),
        ("緊急", 2, false),
        ("high priority", 2, true),
        ("urgent", 2, true),
        ("p0", 2, true),
        ("p1", 2, true),
        ("中优先级", 1, false),
        ("優先度中", 1, false),
        ("中优", 1, false),
        ("medium priority", 1, true),
        ("important", 1, true),
        ("p2", 1, true),
        ("低优先级", 0, false),
        ("優先度低", 0, false),
        ("低优", 0, false),
        ("不急", 0, false),
        ("low priority", 0, true),
    ];
    for (kw, prio, word_bound) in exact_cues {
        if word_bound && !ascii {
            continue;
        }
        let matched = if word_bound {
            replace_ci_word(work, kw)
        } else {
            replace_ci(work, kw)
        };
        if let Some(m) = matched {
            tokens.push(NlToken {
                kind: NlTokenKind::Priority,
                text: m,
            });
            return Some(prio);
        }
    }

    // `!!!` / `!!` 紧迫感叹号标记
    for bangs in ["!!!", "!!", "！！！", "！！"] {
        if replace_once(work, bangs) {
            tokens.push(NlToken {
                kind: NlTokenKind::Priority,
                text: bangs.to_string(),
            });
            return Some(2);
        }
    }

    // 边界感知匹配「重要」，防止拆坏「整理重要客户资料」
    if let Some(pos) = work.find("重要") {
        let end = pos + "重要".len();
        let before_sep = work[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '/' | '#'));
        let after_sep = work[end..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '/' | '!' | '！'));
        if before_sep && after_sep {
            work.replace_range(pos..end, " ");
            tokens.push(NlToken {
                kind: NlTokenKind::Priority,
                text: "重要".to_string(),
            });
            return Some(1);
        }
    }
    None
}

fn extract_color_tag(work: &mut String) -> Option<CalendarColor> {
    if !work.contains('#') {
        return None;
    }
    let tags: [(&str, CalendarColor); 34] = [
        ("#工作", CalendarColor::Amber),
        ("#交付", CalendarColor::Amber),
        ("#提醒", CalendarColor::Sun),
        ("#灵感", CalendarColor::Sun),
        ("#健康", CalendarColor::Mint),
        ("#日常", CalendarColor::Mint),
        ("#运动", CalendarColor::Mint),
        ("#专注", CalendarColor::Teal),
        ("#深度", CalendarColor::Teal),
        ("#生活", CalendarColor::Lavender),
        ("#个人", CalendarColor::Lavender),
        ("#重要", CalendarColor::Coral),
        ("#焦点", CalendarColor::Coral),
        ("#学习", CalendarColor::Sky),
        ("#探索", CalendarColor::Sky),
        ("#社交", CalendarColor::Rose),
        ("#约会", CalendarColor::Rose),
        ("#家庭", CalendarColor::Mocha),
        ("#其他", CalendarColor::Slate),
        ("#amber", CalendarColor::Amber),
        ("#orange", CalendarColor::Amber),
        ("#sun", CalendarColor::Sun),
        ("#yellow", CalendarColor::Sun),
        ("#mint", CalendarColor::Mint),
        ("#green", CalendarColor::Mint),
        ("#teal", CalendarColor::Teal),
        ("#lavender", CalendarColor::Lavender),
        ("#purple", CalendarColor::Lavender),
        ("#coral", CalendarColor::Coral),
        ("#red", CalendarColor::Coral),
        ("#sky", CalendarColor::Sky),
        ("#blue", CalendarColor::Sky),
        ("#rose", CalendarColor::Rose),
        ("#pink", CalendarColor::Rose),
    ];
    for (tag, col) in tags {
        if replace_ci(work, tag).is_some() {
            return Some(col);
        }
    }
    for (tag, col) in [
        ("#mocha", CalendarColor::Mocha),
        ("#brown", CalendarColor::Mocha),
        ("#slate", CalendarColor::Slate),
        ("#gray", CalendarColor::Slate),
    ] {
        if replace_ci(work, tag).is_some() {
            return Some(col);
        }
    }
    None
}

fn extract_no_date(work: &mut String, tokens: &mut Vec<NlToken>) -> bool {
    for kw in [
        "无截止日期",
        "不设日期",
        "无日期",
        "无截止",
        "期限なし",
        "日付なし",
        "期限未定",
        "no due date",
        "no date",
    ] {
        if let Some(m) = replace_ci(work, kw) {
            tokens.push(NlToken {
                kind: NlTokenKind::Day,
                text: m,
            });
            return true;
        }
    }
    false
}

fn extract_all_day_cue(work: &mut String, tokens: &mut Vec<NlToken>) -> bool {
    let ascii = has_ascii_alpha(work);
    for (kw, word_bound) in [
        ("全天", false),
        ("整天", false),
        ("終日", false),
        ("一日中", false),
        ("all-day", true),
        ("all day", true),
    ] {
        if word_bound && !ascii {
            continue;
        }
        let matched = if word_bound {
            replace_ci_word(work, kw)
        } else {
            replace_ci(work, kw)
        };
        if let Some(m) = matched {
            tokens.push(NlToken {
                kind: NlTokenKind::AllDay,
                text: m,
            });
            return true;
        }
    }
    false
}

fn next_month_day(today: NaiveDate, day: u32) -> Option<NaiveDate> {
    if !(1..=31).contains(&day) {
        return None;
    }
    let base_month_idx = today.year() * 12 + (today.month() as i32 - 1);
    for offset in 0..=12 {
        let total = base_month_idx + offset;
        let y = total.div_euclid(12);
        let m = (total.rem_euclid(12) + 1) as u32;
        if let Some(cand) = NaiveDate::from_ymd_opt(y, m, day)
            && cand >= today
        {
            return Some(cand);
        }
    }
    None
}

fn next_weekday_from_mask(today: NaiveDate, mask: u8) -> Option<NaiveDate> {
    let m = mask & 0x7F;
    if m == 0 {
        return None;
    }
    let cur_wd = today.weekday().num_days_from_monday();
    for off in 0..7u32 {
        let wd = (cur_wd + off) % 7;
        if (m & (1u8 << wd)) != 0 {
            return Some(today + Duration::days(i64::from(off)));
        }
    }
    None
}

fn next_nth_weekday_date(today: NaiveDate, nth: i8, weekday: u8) -> Option<NaiveDate> {
    let base_month_idx = today.year() * 12 + (today.month() as i32 - 1);
    for offset in 0..=12 {
        let total = base_month_idx + offset;
        let y = total.div_euclid(12);
        let m = (total.rem_euclid(12) + 1) as u32;
        if let Some(d) = nth_weekday_in_month(y, m, nth, weekday)
            && d >= today
        {
            return Some(d);
        }
    }
    None
}

fn parse_small_zh_or_ascii_interval(s: &str) -> Option<(u16, usize)> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let n = digits.parse::<u16>().ok()?;
        if (2..=99).contains(&n) {
            return Some((n, digits.len()));
        }
        return None;
    }
    for (kw, val) in [
        ("两", 2u16),
        ("兩", 2),
        ("二", 2),
        ("三", 3),
        ("四", 4),
        ("五", 5),
        ("六", 6),
        ("七", 7),
        ("八", 8),
        ("九", 9),
        ("十", 10),
    ] {
        if s.starts_with(kw) {
            return Some((val, kw.len()));
        }
    }
    None
}

fn parse_en_weekday_prefix(s: &str) -> Option<(u8, usize)> {
    const EN_WD: [(&str, u8); 14] = [
        ("monday", 0),
        ("tuesday", 1),
        ("wednesday", 2),
        ("thursday", 3),
        ("friday", 4),
        ("saturday", 5),
        ("sunday", 6),
        ("mon", 0),
        ("tue", 1),
        ("wed", 2),
        ("thu", 3),
        ("fri", 4),
        ("sat", 5),
        ("sun", 6),
    ];
    for (kw, wd) in EN_WD {
        if starts_with_ascii_ci(s, kw) {
            let len = kw.len();
            if s.as_bytes()
                .get(len)
                .is_none_or(|b| !b.is_ascii_alphabetic())
            {
                return Some((wd, len));
            }
        }
    }
    None
}

fn parse_zh_weekday_char(ch: char, allow_tian: bool) -> Option<u8> {
    match ch {
        '一' => Some(0),
        '二' => Some(1),
        '三' => Some(2),
        '四' => Some(3),
        '五' => Some(4),
        '六' => Some(5),
        '日' => Some(6),
        '天' if allow_tian => Some(6),
        _ => None,
    }
}

fn parse_ja_weekday_char(ch: char) -> Option<u8> {
    match ch {
        '月' => Some(0),
        '火' => Some(1),
        '水' => Some(2),
        '木' => Some(3),
        '金' => Some(4),
        '土' => Some(5),
        '日' => Some(6),
        _ => None,
    }
}

fn parse_iso_ymd_prefix(s: &str) -> Option<(NaiveDate, usize)> {
    // Matches YYYY-MM-DD or YYYY/MM/DD
    let bytes = s.as_bytes();
    if bytes.len() < 8 {
        return None;
    }
    let y_len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if y_len != 4 {
        return None;
    }
    let sep = *bytes.get(4)?;
    if sep != b'-' && sep != b'/' {
        return None;
    }
    let after_y = &s[5..];
    let m_len = after_y.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&m_len) || after_y.as_bytes().get(m_len) != Some(&sep) {
        return None;
    }
    let after_m = &after_y[m_len + 1..];
    let d_len = after_m.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&d_len) {
        return None;
    }
    let total = 4 + 1 + m_len + 1 + d_len;
    if s.as_bytes()
        .get(total)
        .is_some_and(u8::is_ascii_digit)
    {
        return None;
    }
    let y: i32 = s[..4].parse().ok()?;
    let m: u32 = after_y[..m_len].parse().ok()?;
    let d: u32 = after_m[..d_len].parse().ok()?;
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    Some((date, total))
}

fn parse_cjk_ymd_prefix(s: &str) -> Option<(NaiveDate, usize)> {
    // Matches YYYY年M月D日
    let y_len = s.bytes().take_while(u8::is_ascii_digit).count();
    if y_len != 4 {
        return None;
    }
    let after_y = s[4..].strip_prefix('年')?;
    let m_len = after_y.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&m_len) {
        return None;
    }
    let after_m = after_y[m_len..].strip_prefix('月')?;
    let d_len = after_m.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&d_len) {
        return None;
    }
    let after_d = &after_m[d_len..];
    let day_suf_len = if after_d.starts_with('日') {
        '日'.len_utf8()
    } else if after_d.starts_with('号') {
        '号'.len_utf8()
    } else {
        return None;
    };
    let y: i32 = s[..4].parse().ok()?;
    let m: u32 = after_y[..m_len].parse().ok()?;
    let d: u32 = after_m[..d_len].parse().ok()?;
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    let consumed = 4 + '年'.len_utf8() + m_len + '月'.len_utf8() + d_len + day_suf_len;
    Some((date, consumed))
}

fn extract_recurrence_end(work: &mut String, tokens: &mut Vec<NlToken>) -> RecurrenceEnd {
    // 1. Zh / Ja Until: `直到YYYY-MM-DD` / `至YYYY-MM-DD` / `直到YYYY年M月D日`
    for pref in ["直到", "截止至", "截止到", "至"] {
        if let Some(pos) = work.find(pref) {
            let after_pref = &work[pos + pref.len()..];
            let ws = after_pref.len() - after_pref.trim_start().len();
            let cand = &after_pref[ws..];
            if let Some((d, d_len)) =
                parse_iso_ymd_prefix(cand).or_else(|| parse_cjk_ymd_prefix(cand))
            {
                let end = pos + pref.len() + ws + d_len;
                let matched = work[pos..end].to_string();
                work.replace_range(pos..end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: matched,
                });
                return RecurrenceEnd::Until(d);
            }
        }
    }

    // 2. Ja Until: `YYYY-MM-DDまで` / `YYYY/MM/DDまで` / `YYYY年M月D日まで`
    if let Some(made_pos) = work.find("まで") {
        let before = work[..made_pos].trim_end();
        // Scan backwards for start of 4-digit year
        let mut best: Option<(usize, NaiveDate)> = None;
        for (idx, _) in before.char_indices() {
            let slice = &before[idx..];
            if let Some((d, len)) =
                parse_iso_ymd_prefix(slice).or_else(|| parse_cjk_ymd_prefix(slice))
                && idx + len == before.len()
            {
                best = Some((idx, d));
                break;
            }
        }
        if let Some((start, d)) = best {
            let end = made_pos + "まで".len();
            let matched = work[start..end].to_string();
            work.replace_range(start..end, TOKEN_SEP);
            tokens.push(NlToken {
                kind: NlTokenKind::Recurrence,
                text: matched,
            });
            return RecurrenceEnd::Until(d);
        }
    }

    // 3. En Until: `until YYYY-MM-DD` / `until YYYY/MM/DD`
    if has_ascii_alpha(work) {
        let mut from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, "until", from) {
            let after_kw = pos + 5;
            if is_ascii_word_boundary(work, pos, after_kw) {
                let rest = &work[after_kw..];
                let ws = rest.len() - rest.trim_start().len();
                if ws > 0
                    && let Some((d, d_len)) = parse_iso_ymd_prefix(&rest[ws..])
                {
                    let end = after_kw + ws + d_len;
                    let matched = work[pos..end].to_string();
                    work.replace_range(pos..end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return RecurrenceEnd::Until(d);
                }
            }
            from = after_kw;
        }
    }

    // 4. Zh Count: `共N次` / `一共N次` / `重复N次`
    for pref in ["一共", "重复", "共"] {
        if let Some(pos) = work.find(pref) {
            let rest = &work[pos + pref.len()..];
            let ws1 = rest.len() - rest.trim_start().len();
            let num_slice = &rest[ws1..];
            let n_len = num_slice.bytes().take_while(u8::is_ascii_digit).count();
            if n_len > 0
                && let Ok(n) = num_slice[..n_len].parse::<u32>()
                && (1..=999).contains(&n)
            {
                let after_n = &num_slice[n_len..];
                let ws2 = after_n.len() - after_n.trim_start().len();
                if after_n[ws2..].starts_with('次') {
                    let end = pos + pref.len() + ws1 + n_len + ws2 + '次'.len_utf8();
                    let matched = work[pos..end].to_string();
                    work.replace_range(pos..end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return RecurrenceEnd::Count(n);
                }
            }
        }
    }

    // 5. Ja Count: `計N回` / `合計N回` / `N回繰り返す` / `N回繰り返し`
    for pref in ["合計", "計"] {
        if let Some(pos) = work.find(pref) {
            let rest = &work[pos + pref.len()..];
            let n_len = rest.bytes().take_while(u8::is_ascii_digit).count();
            if n_len > 0
                && let Ok(n) = rest[..n_len].parse::<u32>()
                && (1..=999).contains(&n)
                && rest[n_len..].starts_with('回')
            {
                let end = pos + pref.len() + n_len + '回'.len_utf8();
                let matched = work[pos..end].to_string();
                work.replace_range(pos..end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: matched,
                });
                return RecurrenceEnd::Count(n);
            }
        }
    }
    for suf in ["回繰り返す", "回繰り返し"] {
        if let Some(pos) = work.find(suf) {
            let before = &work[..pos];
            let digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if !digits.is_empty()
                && let Ok(n) = digits.parse::<u32>()
                && (1..=999).contains(&n)
            {
                let start = pos - digits.len();
                let end = pos + suf.len();
                let matched = work[start..end].to_string();
                work.replace_range(start..end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: matched,
                });
                return RecurrenceEnd::Count(n);
            }
        }
    }

    // 6. En Count: `for N times`
    if has_ascii_alpha(work) {
        let mut from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, "for ", from) {
            if is_ascii_word_boundary(work, pos, pos + 3) {
                let after_for = &work[pos + 4..];
                let ws1 = after_for.len() - after_for.trim_start().len();
                let num_slice = &after_for[ws1..];
                let n_len = num_slice.bytes().take_while(u8::is_ascii_digit).count();
                if n_len > 0
                    && let Ok(n) = num_slice[..n_len].parse::<u32>()
                    && (1..=999).contains(&n)
                {
                    let after_n = &num_slice[n_len..];
                    let ws2 = after_n.len() - after_n.trim_start().len();
                    let kw_slice = &after_n[ws2..];
                    for kw in ["times", "time"] {
                        if starts_with_ascii_ci(kw_slice, kw) {
                            let end = pos + 4 + ws1 + n_len + ws2 + kw.len();
                            if is_ascii_word_boundary(work, end - kw.len(), end) {
                                let matched = work[pos..end].to_string();
                                work.replace_range(pos..end, TOKEN_SEP);
                                tokens.push(NlToken {
                                    kind: NlTokenKind::Recurrence,
                                    text: matched,
                                });
                                return RecurrenceEnd::Count(n);
                            }
                        }
                    }
                }
            }
            from = pos + 4;
        }
    }

    RecurrenceEnd::Never
}

fn extract_monthly_nth_weekday(
    work: &mut String,
    today: NaiveDate,
    tokens: &mut Vec<NlToken>,
) -> Option<(u16, MonthlyRuleMode, Option<NaiveDate>)> {
    // 1. Zh: `每月最后一个周五` / `每月第2个周二` / `每2个月最后一个周五`
    if work.contains('每') {
        let mut candidates: Vec<(usize, usize, u16)> = Vec::new();
        if let Some(pos) = work.find("每月") {
            candidates.push((pos, pos + "每月".len(), 1));
        }
        for pref in ["每隔", "每"] {
            let mut from = 0usize;
            while let Some(rel) = work[from..].find(pref) {
                let pos = from + rel;
                let after = &work[pos + pref.len()..];
                if let Some((n, n_len)) = parse_small_zh_or_ascii_interval(after) {
                    let after_n = &after[n_len..];
                    for unit in ["个月", "個月", "月"] {
                        if after_n.starts_with(unit) {
                            candidates.push((pos, pos + pref.len() + n_len + unit.len(), n));
                            break;
                        }
                    }
                }
                from = pos + pref.len();
            }
        }
        for (start, after_pref_pos, interval) in candidates {
            let rest = &work[after_pref_pos..];
            let (nth, ord_len) = if let Some(s) = rest
                .strip_prefix("最后一个")
                .map(|_| ("最后一个".len(), -1i8))
                .or_else(|| rest.strip_prefix("最後一個").map(|_| ("最後一個".len(), -1i8)))
                .or_else(|| rest.strip_prefix("最后").map(|_| ("最后".len(), -1i8)))
            {
                (s.1, s.0)
            } else if let Some(after_di) = rest.strip_prefix('第') {
                let (ord_opt, d_len) = match after_di.chars().next() {
                    Some('1') | Some('一') => (Some(1i8), after_di.chars().next().unwrap().len_utf8()),
                    Some('2') | Some('二') => (Some(2i8), after_di.chars().next().unwrap().len_utf8()),
                    Some('3') | Some('三') => (Some(3i8), after_di.chars().next().unwrap().len_utf8()),
                    Some('4') | Some('四') => (Some(4i8), after_di.chars().next().unwrap().len_utf8()),
                    _ => (None, 0),
                };
                if let Some(ord) = ord_opt {
                    let after_ord = &after_di[d_len..];
                    let ge_len = if after_ord.starts_with('个') {
                        '个'.len_utf8()
                    } else if after_ord.starts_with('個') {
                        '個'.len_utf8()
                    } else {
                        0
                    };
                    (ord, '第'.len_utf8() + d_len + ge_len)
                } else {
                    continue;
                }
            } else {
                continue;
            };
            let after_ord = &rest[ord_len..];
            for wd_pref in ["星期", "礼拜", "周"] {
                if let Some(after_wdp) = after_ord.strip_prefix(wd_pref)
                    && let Some(ch) = after_wdp.chars().next()
                    && let Some(wd) = parse_zh_weekday_char(ch, true)
                {
                    let end = after_pref_pos + ord_len + wd_pref.len() + ch.len_utf8();
                    let matched = work[start..end].to_string();
                    work.replace_range(start..end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return Some((
                        interval,
                        MonthlyRuleMode::NthWeekday { nth, weekday: wd },
                        next_nth_weekday_date(today, nth, wd),
                    ));
                }
            }
        }
    }

    // 2. Ja: `毎月最終金曜` / `毎月最終金曜日` / `毎月最後の金曜` / `毎月第2火曜` / `毎月第2火曜日`
    if let Some(pos) = work.find("毎月") {
        let rest = &work[pos + "毎月".len()..];
        let (nth_opt, ord_len) = if rest.starts_with("最後の") {
            (Some(-1i8), "最後の".len())
        } else if rest.starts_with("最終の") {
            (Some(-1i8), "最終の".len())
        } else if rest.starts_with("最終") {
            (Some(-1i8), "最終".len())
        } else if let Some(after_di) = rest.strip_prefix('第') {
            match after_di.chars().next() {
                Some('1') => (Some(1i8), '第'.len_utf8() + 1),
                Some('2') => (Some(2i8), '第'.len_utf8() + 1),
                Some('3') => (Some(3i8), '第'.len_utf8() + 1),
                Some('4') => (Some(4i8), '第'.len_utf8() + 1),
                _ => (None, 0),
            }
        } else {
            (None, 0)
        };
        if let Some(nth) = nth_opt {
            let after_ord = &rest[ord_len..];
            if let Some(ch) = after_ord.chars().next()
                && let Some(wd) = parse_ja_weekday_char(ch)
            {
                let after_ch = &after_ord[ch.len_utf8()..];
                let suf_len = if after_ch.starts_with("曜日") {
                    "曜日".len()
                } else if after_ch.starts_with('曜') {
                    '曜'.len_utf8()
                } else {
                    0
                };
                if suf_len > 0 {
                    let mut end = pos + "毎月".len() + ord_len + ch.len_utf8() + suf_len;
                    let matched = work[pos..end].to_string();
                    if work[end..].starts_with('の') {
                        end += 'の'.len_utf8();
                    }
                    work.replace_range(pos..end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return Some((
                        1,
                        MonthlyRuleMode::NthWeekday { nth, weekday: wd },
                        next_nth_weekday_date(today, nth, wd),
                    ));
                }
            }
        }
    }

    // 3. En: `(last|1st|2nd|3rd|4th|first|second|third|fourth) <weekday> of (every|each) month`
    if has_ascii_alpha(work) {
        const EN_ORDS: [(&str, i8); 9] = [
            ("last ", -1),
            ("1st ", 1),
            ("2nd ", 2),
            ("3rd ", 3),
            ("4th ", 4),
            ("first ", 1),
            ("second ", 2),
            ("third ", 3),
            ("fourth ", 4),
        ];
        for (ord_kw, nth) in EN_ORDS {
            let mut from = 0usize;
            while let Some(pos) = find_ascii_ci_from(work, ord_kw, from) {
                if is_ascii_word_boundary(work, pos, pos + ord_kw.len() - 1) {
                    let after_ord = &work[pos + ord_kw.len()..];
                    if let Some((wd, wd_len)) = parse_en_weekday_prefix(after_ord) {
                        let after_wd = &after_ord[wd_len..];
                        for tail in [" of every month", " of each month"] {
                            if starts_with_ascii_ci(after_wd, tail) {
                                let end = pos + ord_kw.len() + wd_len + tail.len();
                                if is_ascii_word_boundary(work, pos, end) {
                                    // Optionally absorb preceding "the " or "on the "
                                    let mut start = pos;
                                    let before_trim = work[..start].trim_end_matches(' ');
                                    if ends_with_ascii_ci(before_trim, "on the")
                                        && is_ascii_word_boundary(
                                            before_trim,
                                            before_trim.len() - 6,
                                            before_trim.len(),
                                        )
                                    {
                                        start = before_trim.len() - 6;
                                    } else if ends_with_ascii_ci(before_trim, "the")
                                        && is_ascii_word_boundary(
                                            before_trim,
                                            before_trim.len() - 3,
                                            before_trim.len(),
                                        )
                                    {
                                        start = before_trim.len() - 3;
                                    }
                                    let matched = work[start..end].to_string();
                                    work.replace_range(start..end, TOKEN_SEP);
                                    tokens.push(NlToken {
                                        kind: NlTokenKind::Recurrence,
                                        text: matched,
                                    });
                                    return Some((
                                        1,
                                        MonthlyRuleMode::NthWeekday { nth, weekday: wd },
                                        next_nth_weekday_date(today, nth, wd),
                                    ));
                                }
                            }
                        }
                    }
                }
                from = pos + ord_kw.len();
            }
        }
    }

    None
}

fn extract_multi_weekday(
    work: &mut String,
    today: NaiveDate,
    tokens: &mut Vec<NlToken>,
) -> Option<(u16, u8, Option<NaiveDate>)> {
    // 1. Zh: `每周二四` / `每周二、四` / `每周一三五` / `每周二和周四` / `每两周二、四` / `每隔2周一三五`
    if work.contains('每') {
        let mut starts: Vec<(usize, usize, u16)> = Vec::new();
        for pref in ["每隔", "每"] {
            let mut from = 0usize;
            while let Some(rel) = work[from..].find(pref) {
                let pos = from + rel;
                let after = &work[pos + pref.len()..];
                if let Some((n, n_len)) = parse_small_zh_or_ascii_interval(after) {
                    let after_n = &after[n_len..];
                    for unit in ["个星期", "个礼拜", "个周", "星期", "礼拜", "周"] {
                        if after_n.starts_with(unit) {
                            starts.push((pos, pos + pref.len() + n_len + unit.len(), n));
                            break;
                        }
                    }
                }
                from = pos + pref.len();
            }
        }
        for pref in ["每周", "每星期", "每礼拜"] {
            if let Some(pos) = work.find(pref) {
                starts.push((pos, pos + pref.len(), 1));
            }
        }

        for (start, body_start, interval) in starts {
            let mut idx = body_start;
            let mut mask = 0u8;
            let mut count = 0usize;
            let mut last_good_end = body_start;
            let mut first_had_wd_prefix = false;

            loop {
                let rest = &work[idx..];
                // Skip optional separator between weekdays (only after first weekday)
                let mut sep_len = 0usize;
                if count > 0 {
                    for sep in ["、", "，", ",", "/", "和", "与", "及", " "] {
                        if rest.starts_with(sep) {
                            sep_len = sep.len();
                            break;
                        }
                    }
                }
                let after_sep = &rest[sep_len..];
                // Optional repeated `周` / `星期` / `礼拜`
                let mut wd_pref_len = 0usize;
                for p in ["星期", "礼拜", "周"] {
                    if after_sep.starts_with(p) {
                        wd_pref_len = p.len();
                        break;
                    }
                }
                let after_pref = &after_sep[wd_pref_len..];
                let allow_tian = wd_pref_len > 0 || count == 0;
                let Some(ch) = after_pref.chars().next() else {
                    break;
                };
                let Some(wd) = parse_zh_weekday_char(ch, allow_tian) else {
                    break;
                };
                // Guard against `每周一天` / `每两周一次` being misread as weekday Mon
                if count == 0 && wd_pref_len == 0 && ch == '一' {
                    let after_ch = &after_pref[ch.len_utf8()..];
                    if after_ch.starts_with('天')
                        || after_ch.starts_with('次')
                        || after_ch.starts_with('回')
                        || after_ch.starts_with('个')
                        || after_ch.starts_with('场')
                    {
                        break;
                    }
                }
                if count == 0 && wd_pref_len > 0 {
                    first_had_wd_prefix = true;
                }
                mask |= 1u8 << wd;
                count += 1;
                idx += sep_len + wd_pref_len + ch.len_utf8();
                last_good_end = idx;
            }

            if count >= 2 || (interval > 1 && count == 1 && first_had_wd_prefix) {
                let matched = work[start..last_good_end].to_string();
                work.replace_range(start..last_good_end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: matched,
                });
                let by_weekdays = if count >= 2 { mask } else { 0 };
                return Some((interval, by_weekdays, next_weekday_from_mask(today, mask)));
            }
        }
    }

    // 2. Ja: `毎週火木` / `毎週月水金` / `毎週火、木` / `毎週火曜と木曜` / `隔週月水金`
    if work.contains("毎週") || work.contains("隔週") {
        let mut starts: Vec<(usize, usize, u16)> = Vec::new();
        for (pref, iv) in [("隔週の", 2u16), ("隔週", 2), ("毎週の", 1), ("毎週", 1)] {
            if let Some(pos) = work.find(pref) {
                starts.push((pos, pos + pref.len(), iv));
            }
        }
        for (start, body_start, interval) in starts {
            let mut idx = body_start;
            let mut mask = 0u8;
            let mut count = 0usize;
            let mut last_good_end = body_start;
            let mut first_had_youbi = false;

            loop {
                let rest = &work[idx..];
                let mut sep_len = 0usize;
                if count > 0 {
                    for sep in ["、", "・", "と", ",", "/", " "] {
                        if rest.starts_with(sep) {
                            sep_len = sep.len();
                            break;
                        }
                    }
                }
                let after_sep = &rest[sep_len..];
                let Some(ch) = after_sep.chars().next() else {
                    break;
                };
                let Some(wd) = parse_ja_weekday_char(ch) else {
                    break;
                };
                let after_ch = &after_sep[ch.len_utf8()..];
                // Greedily consume `曜日` / `曜` so `曜日`'s `日` is never misread as Sunday!
                let suf_len = if after_ch.starts_with("曜日") {
                    "曜日".len()
                } else if after_ch.starts_with('曜') {
                    '曜'.len_utf8()
                } else {
                    0
                };
                if count == 0 && suf_len > 0 {
                    first_had_youbi = true;
                }
                mask |= 1u8 << wd;
                count += 1;
                idx += sep_len + ch.len_utf8() + suf_len;
                last_good_end = idx;
            }

            if count >= 2 || (interval > 1 && count == 1 && first_had_youbi) {
                let mut end = last_good_end;
                let matched = work[start..end].to_string();
                if work[end..].starts_with('の') {
                    end += 'の'.len_utf8();
                }
                work.replace_range(start..end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: matched,
                });
                let by_weekdays = if count >= 2 { mask } else { 0 };
                return Some((interval, by_weekdays, next_weekday_from_mask(today, mask)));
            }
        }
    }

    // 3. En: `every Tue and Thu` / `every Mon, Wed, Fri` / `every Mon, Wed and Fri`
    if has_ascii_alpha(work) {
        let mut from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, "every ", from) {
            if is_ascii_word_boundary(work, pos, pos + 5) {
                let mut idx = pos + 6;
                let mut mask = 0u8;
                let mut count = 0usize;
                let mut last_good_end = idx;

                loop {
                    let rest = &work[idx..];
                    let mut sep_len = 0usize;
                    if count > 0 {
                        for sep in [", and ", " and ", ", ", " & ", "/"] {
                            if starts_with_ascii_ci(rest, sep) {
                                sep_len = sep.len();
                                break;
                            }
                        }
                        if sep_len == 0 {
                            break;
                        }
                    }
                    let after_sep = &rest[sep_len..];
                    let Some((wd, wd_len)) = parse_en_weekday_prefix(after_sep) else {
                        break;
                    };
                    mask |= 1u8 << wd;
                    count += 1;
                    idx += sep_len + wd_len;
                    last_good_end = idx;
                }

                if count >= 2 {
                    let matched = work[pos..last_good_end].to_string();
                    work.replace_range(pos..last_good_end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return Some((1, mask, next_weekday_from_mask(today, mask)));
                }
            }
            from = pos + 6;
        }
    }

    None
}

fn extract_interval_recurrence(
    work: &mut String,
    tokens: &mut Vec<NlToken>,
) -> Option<(Recurrence, u16)> {
    // 1. Zh: `每两天`/`每隔2天`/`每2周`/`每两周`/`每隔2周`/`每3个月`/`每2年`
    if work.contains('每') {
        for pref in ["每隔", "每"] {
            let mut from = 0usize;
            while let Some(rel) = work[from..].find(pref) {
                let pos = from + rel;
                let after = &work[pos + pref.len()..];
                if let Some((n, n_len)) = parse_small_zh_or_ascii_interval(after) {
                    let after_n = &after[n_len..];
                    let units: [(&str, Recurrence); 10] = [
                        ("个星期", Recurrence::Weekly),
                        ("个礼拜", Recurrence::Weekly),
                        ("个月", Recurrence::Monthly),
                        ("個月", Recurrence::Monthly),
                        ("个周", Recurrence::Weekly),
                        ("星期", Recurrence::Weekly),
                        ("礼拜", Recurrence::Weekly),
                        ("天", Recurrence::Daily),
                        ("日", Recurrence::Daily),
                        ("周", Recurrence::Weekly),
                    ];
                    let mut matched_unit: Option<(&str, Recurrence)> = None;
                    for (u, rec) in units {
                        if after_n.starts_with(u) {
                            matched_unit = Some((u, rec));
                            break;
                        }
                    }
                    if matched_unit.is_none() {
                        for (u, rec) in [("月", Recurrence::Monthly), ("年", Recurrence::Yearly)] {
                            if after_n.starts_with(u) {
                                matched_unit = Some((u, rec));
                                break;
                            }
                        }
                    }
                    if let Some((u, rec)) = matched_unit {
                        let end = pos + pref.len() + n_len + u.len();
                        let matched = work[pos..end].to_string();
                        work.replace_range(pos..end, TOKEN_SEP);
                        tokens.push(NlToken {
                            kind: NlTokenKind::Recurrence,
                            text: matched,
                        });
                        return Some((rec, n));
                    }
                }
                from = pos + pref.len();
            }
        }
    }

    // 2. Ja: `隔日` / `隔週` / `隔月` / `隔年` / `N日ごと` / `N週間ごと` / `Nか月ごと` / `N年ごと`
    for (kw, rec, iv) in [
        ("隔週", Recurrence::Weekly, 2u16),
        ("隔日", Recurrence::Daily, 2),
        ("隔月", Recurrence::Monthly, 2),
        ("隔年", Recurrence::Yearly, 2),
    ] {
        if let Some(pos) = work.find(kw) {
            let mut end = pos + kw.len();
            let matched = work[pos..end].to_string();
            if work[end..].starts_with('の') {
                end += 'の'.len_utf8();
            }
            work.replace_range(pos..end, TOKEN_SEP);
            tokens.push(NlToken {
                kind: NlTokenKind::Recurrence,
                text: matched,
            });
            return Some((rec, iv));
        }
    }
    if work.contains("ごと") || work.contains("おき") {
        let ja_units: [(&str, Recurrence); 12] = [
            ("週間ごと", Recurrence::Weekly),
            ("週間おき", Recurrence::Weekly),
            ("週ごと", Recurrence::Weekly),
            ("週おき", Recurrence::Weekly),
            ("か月ごと", Recurrence::Monthly),
            ("ヶ月ごと", Recurrence::Monthly),
            ("カ月ごと", Recurrence::Monthly),
            ("か月おき", Recurrence::Monthly),
            ("日ごと", Recurrence::Daily),
            ("日おき", Recurrence::Daily),
            ("年ごと", Recurrence::Yearly),
            ("年おき", Recurrence::Yearly),
        ];
        for (suf, rec) in ja_units {
            if let Some(pos) = work.find(suf) {
                let before = &work[..pos];
                let digits: String = before
                    .chars()
                    .rev()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                if !digits.is_empty()
                    && let Ok(n) = digits.parse::<u16>()
                    && (2..=99).contains(&n)
                {
                    let start = pos - digits.len();
                    let mut end = pos + suf.len();
                    let matched = work[start..end].to_string();
                    if work[end..].starts_with('に') || work[end..].starts_with('の') {
                        end += work[end..].chars().next().map_or(0, char::len_utf8);
                    }
                    work.replace_range(start..end, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    return Some((rec, n));
                }
            }
        }
    }

    // 3. En: `biweekly` / `every other (day|week|month|year)` / `every N (days|weeks|months|years)`
    if has_ascii_alpha(work) {
        for (kw, rec, iv) in [
            ("every other week", Recurrence::Weekly, 2u16),
            ("every other day", Recurrence::Daily, 2),
            ("every other month", Recurrence::Monthly, 2),
            ("every other year", Recurrence::Yearly, 2),
            ("bi-weekly", Recurrence::Weekly, 2),
            ("biweekly", Recurrence::Weekly, 2),
        ] {
            if let Some(m) = replace_ci_word(work, kw) {
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: m,
                });
                return Some((rec, iv));
            }
        }
        let mut from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, "every ", from) {
            if is_ascii_word_boundary(work, pos, pos + 5) {
                let rest = &work[pos + 6..];
                let n_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                if n_len > 0
                    && let Ok(n) = rest[..n_len].parse::<u16>()
                    && (2..=99).contains(&n)
                {
                    let after_n = &rest[n_len..];
                    let ws = after_n.len() - after_n.trim_start().len();
                    if ws > 0 {
                        let u_slice = &after_n[ws..];
                        for (u, rec) in [
                            ("days", Recurrence::Daily),
                            ("day", Recurrence::Daily),
                            ("weeks", Recurrence::Weekly),
                            ("week", Recurrence::Weekly),
                            ("months", Recurrence::Monthly),
                            ("month", Recurrence::Monthly),
                            ("years", Recurrence::Yearly),
                            ("year", Recurrence::Yearly),
                        ] {
                            if starts_with_ascii_ci(u_slice, u) {
                                let end = pos + 6 + n_len + ws + u.len();
                                if is_ascii_word_boundary(work, end - u.len(), end) {
                                    let matched = work[pos..end].to_string();
                                    work.replace_range(pos..end, TOKEN_SEP);
                                    tokens.push(NlToken {
                                        kind: NlTokenKind::Recurrence,
                                        text: matched,
                                    });
                                    return Some((rec, n));
                                }
                            }
                        }
                    }
                }
            }
            from = pos + 6;
        }
    }

    None
}

fn extract_recurrence(
    work: &mut String,
    today: NaiveDate,
    tokens: &mut Vec<NlToken>,
) -> (Recurrence, Option<RecurrenceRule>, Option<NaiveDate>) {
    let mut base_rec = Recurrence::None;
    let mut rule = RecurrenceRule::default();
    let mut rec_date: Option<NaiveDate> = None;

    // 0a. 月度第 N 个/最后一个周几（优先于简单「每月」匹配）
    if let Some((iv, mode, d)) = extract_monthly_nth_weekday(work, today, tokens) {
        base_rec = Recurrence::Monthly;
        rule.interval = iv;
        rule.monthly_mode = mode;
        rec_date = d;
    }
    // 0b. 每周多选星期 / 带间隔单星期（优先于单周几「每周一」匹配）
    else if let Some((iv, mask, d)) = extract_multi_weekday(work, today, tokens) {
        base_rec = Recurrence::Weekly;
        rule.interval = iv;
        rule.by_weekdays = mask;
        rec_date = d;
    }
    // 0c. 自定义间隔（每两周 / 每隔2天 / 2週間ごと / every 2 weeks / biweekly 等）
    else if let Some((rec, iv)) = extract_interval_recurrence(work, tokens) {
        base_rec = rec;
        rule.interval = iv;
    }

    // 1. 复合每周+单星期：`每周一` / `每星期三` / `每礼拜五`（同时保留周重复和对应目标周几！）
    if base_rec == Recurrence::None && work.contains('每') {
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
        'zh_wk: for prefix in ["每周", "每星期", "每礼拜"] {
            if !work.contains(prefix) {
                continue;
            }
            for (d_str, wd) in zh_days {
                if let Some(pos) = find_concat2(work, prefix, d_str) {
                    let len = prefix.len() + d_str.len();
                    let matched = work[pos..pos + len].to_string();
                    work.replace_range(pos..pos + len, TOKEN_SEP);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Recurrence,
                        text: matched,
                    });
                    base_rec = Recurrence::Weekly;
                    rec_date = Some(next_weekday(today, wd, false));
                    break 'zh_wk;
                }
            }
        }
    }

    // 2. 日语复合毎週+曜日：`毎週月曜日` / `毎週月曜` / `毎週の月曜日`
    if base_rec == Recurrence::None && work.contains("毎週") {
        let ja_days: [(&str, Weekday); 7] = [
            ("月", Weekday::Mon),
            ("火", Weekday::Tue),
            ("水", Weekday::Wed),
            ("木", Weekday::Thu),
            ("金", Weekday::Fri),
            ("土", Weekday::Sat),
            ("日", Weekday::Sun),
        ];
        'ja_wk: for pref in ["毎週の", "毎週"] {
            if !work.contains(pref) {
                continue;
            }
            for suffix in ["曜日", "曜"] {
                if !work.contains(suffix) {
                    continue;
                }
                for (d_str, wd) in ja_days {
                    if let Some(pos) = find_concat3(work, pref, d_str, suffix) {
                        let pat_len = pref.len() + d_str.len() + suffix.len();
                        let matched = work[pos..pos + pat_len].to_string();
                        let mut end = pos + pat_len;
                        if work[end..].starts_with('の') {
                            end += 'の'.len_utf8();
                        }
                        work.replace_range(pos..end, TOKEN_SEP);
                        tokens.push(NlToken {
                            kind: NlTokenKind::Recurrence,
                            text: matched,
                        });
                        base_rec = Recurrence::Weekly;
                        rec_date = Some(next_weekday(today, wd, false));
                        break 'ja_wk;
                    }
                }
            }
        }
    }

    // 3. 英文复合 `every monday` .. `every sun`
    let ascii = has_ascii_alpha(work);
    if base_rec == Recurrence::None && ascii && find_ascii_ci_from(work, "every ", 0).is_some() {
        let en_days: [(&str, Weekday); 14] = [
            ("every monday", Weekday::Mon),
            ("every tuesday", Weekday::Tue),
            ("every wednesday", Weekday::Wed),
            ("every thursday", Weekday::Thu),
            ("every friday", Weekday::Fri),
            ("every saturday", Weekday::Sat),
            ("every sunday", Weekday::Sun),
            ("every mon", Weekday::Mon),
            ("every tue", Weekday::Tue),
            ("every wed", Weekday::Wed),
            ("every thu", Weekday::Thu),
            ("every fri", Weekday::Fri),
            ("every sat", Weekday::Sat),
            ("every sun", Weekday::Sun),
        ];
        for (pat, wd) in en_days {
            if let Some(m) = replace_ci_word(work, pat) {
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: m,
                });
                base_rec = Recurrence::Weekly;
                rec_date = Some(next_weekday(today, wd, false));
                break;
            }
        }
    }

    // 4. 复合每月几号：`每月15日` / `每月15号` / `毎月15日`
    if base_rec == Recurrence::None && (work.contains('每') || work.contains('毎')) {
        for m_pref in ["每月", "毎月"] {
            if let Some(pos) = work.find(m_pref) {
                let after = &work[pos + m_pref.len()..];
                let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    let tail = &after[digits.len()..];
                    let suffix = if tail.starts_with('日') {
                        "日"
                    } else if tail.starts_with('号') {
                        "号"
                    } else {
                        ""
                    };
                    if !suffix.is_empty()
                        && let Ok(day_num) = digits.parse::<u32>()
                        && let Some(d) = next_month_day(today, day_num)
                    {
                        let matched = format!("{m_pref}{digits}{suffix}");
                        replace_once(work, &matched);
                        tokens.push(NlToken {
                            kind: NlTokenKind::Recurrence,
                            text: matched,
                        });
                        base_rec = Recurrence::Monthly;
                        rec_date = Some(d);
                        break;
                    }
                }
            }
        }
    }

    // 5. 常规重复关键词（含 Yearly）
    if base_rec == Recurrence::None {
        let rules: [(&str, Recurrence, bool); 22] = [
            ("每个工作日", Recurrence::Weekdays, false),
            ("每工作日", Recurrence::Weekdays, false),
            ("工作日", Recurrence::Weekdays, false),
            ("每天", Recurrence::Daily, false),
            ("每日", Recurrence::Daily, false),
            ("每周", Recurrence::Weekly, false),
            ("每月", Recurrence::Monthly, false),
            ("每年", Recurrence::Yearly, false),
            ("平日", Recurrence::Weekdays, false),
            ("毎日", Recurrence::Daily, false),
            ("毎週", Recurrence::Weekly, false),
            ("毎月", Recurrence::Monthly, false),
            ("毎年", Recurrence::Yearly, false),
            ("every weekday", Recurrence::Weekdays, true),
            ("every day", Recurrence::Daily, true),
            ("every year", Recurrence::Yearly, true),
            ("weekdays", Recurrence::Weekdays, true),
            ("daily", Recurrence::Daily, true),
            ("weekly", Recurrence::Weekly, true),
            ("monthly", Recurrence::Monthly, true),
            ("yearly", Recurrence::Yearly, true),
            ("annually", Recurrence::Yearly, true),
        ];
        for (kw, rec, word_bound) in rules {
            if word_bound && !ascii {
                continue;
            }
            let matched = if word_bound {
                replace_ci_word(work, kw)
            } else {
                replace_ci(work, kw)
            };
            if let Some(m) = matched {
                tokens.push(NlToken {
                    kind: NlTokenKind::Recurrence,
                    text: m,
                });
                base_rec = rec;
                break;
            }
        }
    }

    if base_rec.is_recurring() {
        rule.end = extract_recurrence_end(work, tokens);
        (base_rec, rule.normalized(), rec_date)
    } else {
        (Recurrence::None, None, None)
    }
}

/// 抽取相对当前时刻的偏移表达（如 `30分钟后` / `半小时后` / `2小时后` / `in 30 minutes` / `30分後`）。
fn extract_relative_offset(
    work: &mut String,
    today: NaiveDate,
    now_mins: u16,
    tokens: &mut Vec<NlToken>,
) -> Option<(NaiveDate, u16, u16)> {
    if work.contains('后') || work.contains('後') {
        // 1. 中/日固定高频短语（含小数、汉字数字与日语「に」后缀）
        let presets: [(&str, u16); 20] = [
            ("一个半小时之后", 90),
            ("一个半小时以后", 90),
            ("一个半小时后", 90),
            ("1个半小时后", 90),
            ("1.5小时之后", 90),
            ("1.5小时后", 90),
            ("1時間半後に", 90),
            ("1時間半後", 90),
            ("半个小时之后", 30),
            ("半个小时后", 30),
            ("半小时之后", 30),
            ("半小时以后", 30),
            ("半小时后", 30),
            ("半時間後に", 30),
            ("半時間後", 30),
            ("一小时后", 60),
            ("一个小时后", 60),
            ("两小时后", 120),
            ("两个小时后", 120),
            ("1時間後に", 60),
        ];
        for (pat, off) in presets {
            if replace_once(work, pat) {
                let total = now_mins as u32 + off as u32;
                let date = today + Duration::days((total / (24 * 60)) as i64);
                let start_min = (total % (24 * 60)) as u16;
                tokens.push(NlToken {
                    kind: NlTokenKind::Time,
                    text: pat.trim_end_matches('に').to_string(),
                });
                return Some((date, start_min, off));
            }
        }

        // 2. 通用 `<数字>(分钟|分|小时|个小时|時間)(之后|以后|后|後に|後)`
        let unit_suffixes: [(&str, u16); 15] = [
            ("分钟之后", 1),
            ("分钟以后", 1),
            ("分钟后", 1),
            ("分之后", 1),
            ("分以后", 1),
            ("分后", 1),
            ("分後に", 1),
            ("分後", 1),
            ("个小时之后", 60),
            ("个小时后", 60),
            ("小时之后", 60),
            ("小时以后", 60),
            ("小时后", 60),
            ("時間後に", 60),
            ("時間後", 60),
        ];
        for (suf, mult) in unit_suffixes {
            if let Some(pos) = work.find(suf) {
                let before = &work[..pos];
                let num_str: String = before
                    .chars()
                    .rev()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                let (val_mins, num_raw) = if !num_str.is_empty() {
                    if let Ok(v) = num_str.parse::<f32>() {
                        let mins = (v * mult as f32).round() as u16;
                        ((1..=12 * 60).contains(&mins).then_some(mins), num_str)
                    } else {
                        (None, String::new())
                    }
                } else {
                    let (zh_opt, zh_raw) = parse_trailing_zh_hour(before);
                    (
                        zh_opt.and_then(|v| {
                            let mins = v.saturating_mul(mult);
                            (1..=12 * 60).contains(&mins).then_some(mins)
                        }),
                        zh_raw,
                    )
                };
                if let Some(off) = val_mins {
                    let matched = format!("{num_raw}{suf}");
                    replace_once(work, &matched);
                    let total = now_mins as u32 + off as u32;
                    let date = today + Duration::days((total / (24 * 60)) as i64);
                    let start_min = (total % (24 * 60)) as u16;
                    tokens.push(NlToken {
                        kind: NlTokenKind::Time,
                        text: matched.trim_end_matches('に').to_string(),
                    });
                    return Some((date, start_min, off));
                }
            }
        }
    }

    // 3. 英文 `in 30 minutes` / `in 2 hours` / `in half an hour` / `in an hour`
    if !has_ascii_alpha(work) {
        return None;
    }
    for (pat, off) in [("in half an hour", 30_u16), ("in an hour", 60_u16)] {
        if let Some(m) = replace_ci_word(work, pat) {
            let total = now_mins as u32 + off as u32;
            let date = today + Duration::days((total / (24 * 60)) as i64);
            let start_min = (total % (24 * 60)) as u16;
            tokens.push(NlToken {
                kind: NlTokenKind::Time,
                text: m,
            });
            return Some((date, start_min, off));
        }
    }
    if let Some(in_pos) = find_ascii_ci_from(work, "in ", 0)
        && work.is_char_boundary(in_pos) && is_ascii_word_boundary(work, in_pos, in_pos + 2) {
            let after_in = &work[in_pos + 3..];
            let num_len = after_in
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            if num_len > 0 {
                let num_str = &after_in[..num_len];
                let rest = after_in[num_len..].trim_start();
                for (u, mult) in [
                    ("minutes", 1_u16),
                    ("minute", 1),
                    ("mins", 1),
                    ("min", 1),
                    ("hours", 60),
                    ("hour", 60),
                    ("hrs", 60),
                    ("hr", 60),
                ] {
                    if starts_with_ascii_ci(rest, u) {
                        let unit_end_in_rest = u.len();
                        let after_unit = &rest[unit_end_in_rest..];
                        if after_unit
                            .chars()
                            .next()
                            .is_none_or(|c| !c.is_ascii_alphanumeric())
                            && let Ok(v) = num_str.parse::<u16>() {
                                let off = v.saturating_mul(mult);
                                if (1..=12 * 60).contains(&off) {
                                    let ws_len = after_in[num_len..].len() - rest.len();
                                    let total_len = 3 + num_len + ws_len + unit_end_in_rest;
                                    let matched = work[in_pos..in_pos + total_len].to_string();
                                    work.replace_range(in_pos..in_pos + total_len, TOKEN_SEP);
                                    let total = now_mins as u32 + off as u32;
                                    let date = today + Duration::days((total / (24 * 60)) as i64);
                                    let start_min = (total % (24 * 60)) as u16;
                                    tokens.push(NlToken {
                                        kind: NlTokenKind::Time,
                                        text: matched,
                                    });
                                    return Some((date, start_min, off));
                                }
                            }
                    }
                }
            }
        }

    None
}

#[inline]
fn match_leading_duration(s: &str, candidates: &[(u16, &[&str])]) -> Option<(u16, usize)> {
    let first = *s.as_bytes().first()?;
    if !first.is_ascii_digit() && first < 0x80 {
        return None;
    }
    let mut best: Option<(u16, usize)> = None;
    for &(mins, dur_strs) in candidates {
        for &ds in dur_strs {
            let d_bytes = ds.as_bytes();
            if d_bytes[0] == first && starts_with_ascii_ci(s, ds) {
                let len = d_bytes.len();
                let end_ok = !d_bytes[len - 1].is_ascii_alphabetic()
                    || s.as_bytes()
                        .get(len)
                        .is_none_or(|b| !b.is_ascii_alphanumeric());
                if end_ok && best.is_none_or(|(_, bl)| len > bl) {
                    best = Some((mins, len));
                }
            }
        }
    }
    best
}

#[inline]
fn match_trailing_duration(s: &str, candidates: &[(u16, &[&str])]) -> Option<(u16, usize)> {
    let last = *s.as_bytes().last()?;
    let last_lo = last.to_ascii_lowercase();
    let mut best: Option<(u16, usize)> = None;
    for &(mins, dur_strs) in candidates {
        for &ds in dur_strs {
            let d_bytes = ds.as_bytes();
            let len = d_bytes.len();
            if d_bytes[len - 1] == last_lo && ends_with_ascii_ci(s, ds) {
                let start = s.len() - len;
                let start_ok = !d_bytes[0].is_ascii_digit()
                    || start == 0
                    || {
                        let prev = s.as_bytes()[start - 1];
                        !prev.is_ascii_digit() && prev != b'.'
                    };
                if start_ok && best.is_none_or(|(_, bl)| len > bl) {
                    best = Some((mins, len));
                }
            }
        }
    }
    best
}

#[inline]
fn match_prefix_before(before: &str, prefixes: &[&str]) -> usize {
    for &p in prefixes {
        if ends_with_ascii_ci(before, p) {
            return p.len();
        }
    }
    0
}

/// 零分配词法匹配：定位关键词 `kw` 在 `work` 中的每个出现位置，直接检查紧邻前后的时长表达式与可选前缀。
fn match_kw_with_duration(
    work: &str,
    kw: &str,
    prefixes: &[&str],
    candidates: &[(u16, &[&str])],
    kw_first: bool,
) -> Option<(usize, usize, u16)> {
    let mut search_from = 0usize;
    while let Some(kw_start) = find_ascii_ci_from(work, kw, search_from) {
        let kw_end = kw_start + kw.len();
        if work.is_char_boundary(kw_start) && work.is_char_boundary(kw_end) {
            let before = &work[..kw_start];
            let after = &work[kw_end..];

            // 1. 关键词后紧跟时长：`{p?}{kw}{ds}` / `{kw} {ds}`
            let after_hit = if let Some((mins, ds_len)) = match_leading_duration(after, candidates)
            {
                let pref_len = match_prefix_before(before, prefixes);
                Some((kw_start - pref_len, kw_end + ds_len, mins, pref_len > 0))
            } else if let Some(after_sp) = after.strip_prefix(' ') {
                match_leading_duration(after_sp, candidates)
                    .map(|(mins, ds_len)| (kw_start, kw_end + 1 + ds_len, mins, false))
            } else {
                None
            };

            // 2. 关键词前紧跟时长：`{p?}{ds}{kw}` / `{p?}{ds} {kw}` / `{ds} to {kw}`
            let (ds_end, allow_prefix) = if ends_with_ascii_ci(before, " to ") {
                (kw_start - 4, false)
            } else if before.ends_with(' ') {
                (kw_start - 1, true)
            } else {
                (kw_start, true)
            };
            let before_hit = match_trailing_duration(&work[..ds_end], candidates).map(
                |(mins, ds_len)| {
                    let ds_start = ds_end - ds_len;
                    let pref_len = if allow_prefix {
                        match_prefix_before(&work[..ds_start], prefixes)
                    } else {
                        0
                    };
                    (ds_start - pref_len, kw_end, mins, pref_len > 0)
                },
            );

            let chosen = match (after_hit, before_hit) {
                (Some(a), Some(b)) => {
                    if a.3 != b.3 {
                        if a.3 { Some(a) } else { Some(b) }
                    } else if kw_first {
                        Some(a)
                    } else {
                        Some(b)
                    }
                }
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            if let Some((span_start, span_end, mins, _)) = chosen {
                return Some((span_start, span_end, mins));
            }
        }
        let step = work[kw_start..].chars().next().map_or(1, char::len_utf8);
        search_from = kw_start + step;
    }
    None
}

fn extract_prep_with_kind(
    work: &mut String,
    tokens: &mut Vec<NlToken>,
) -> (Option<u16>, PrepKind) {
    const PREP_CANDIDATES: &[(u16, &[&str])] = &[
        (5, &["5分钟", "5分", "5m", "5 min", "5 minutes"]),
        (10, &["10分钟", "10分", "10m", "10 min", "10 minutes"]),
        (15, &["15分钟", "15分", "15m", "15 min", "15 minutes"]),
        (20, &["20分钟", "20分", "20m", "20 min", "20 minutes"]),
        (25, &["25分钟", "25分", "25m", "25 min", "25 minutes"]),
        (
            30,
            &["30分钟", "30分", "半小时", "半個小時", "30m", "30 min", "30 minutes"],
        ),
        (40, &["40分钟", "40分", "40m", "40 min", "40 minutes"]),
        (45, &["45分钟", "45分", "45m", "45 min", "45 minutes"]),
        (
            60,
            &[
                "60分钟",
                "1小时",
                "一小时",
                "1个小时",
                "1時間",
                "60m",
                "1h",
                "1 hr",
                "1 hour",
            ],
        ),
        (
            90,
            &[
                "90分钟",
                "1.5小时",
                "一个半小时",
                "1个半小时",
                "1.5時間",
                "90m",
                "1.5h",
                "1.5 hours",
            ],
        ),
        (
            120,
            &[
                "120分钟",
                "2小时",
                "两小时",
                "2个小时",
                "2時間",
                "120m",
                "2h",
                "2 hrs",
                "2 hours",
            ],
        ),
    ];

    let ascii = has_ascii_alpha(work);
    let has_che = work.contains('车');

    let kind_groups: [(PrepKind, bool, &[&str], &[&str]); 5] = [
        (
            PrepKind::Bike,
            ascii || work.contains('骑') || work.contains("自転車"),
            &[
                "骑车到达需要",
                "骑车到达要",
                "骑车过去需要",
                "骑车过去要",
                "骑车去需要",
                "骑车去要",
                "骑行需要",
                "骑行要",
                "骑车需要",
                "骑车要",
                "骑车过去",
                "骑车到达",
                "骑车去",
                "骑行",
                "骑车",
                "自転車で",
                "自転車",
                "cycling",
                "biking",
                "bike",
            ],
            &["提前", "出发", "出行", "路上", "需要", "要", "约", "大概", "前に", "前"],
        ),
        (
            PrepKind::Transit,
            ascii
                || has_che
                || work.contains('铁')
                || work.contains("公交")
                || work.contains("出行")
                || work.contains('路')
                || work.contains("通勤")
                || work.contains('電')
                || work.contains("バス")
                || work.contains("移動"),
            &[
                "坐地铁需要",
                "坐地铁要",
                "坐公交需要",
                "坐公交要",
                "乘车需要",
                "乘车要",
                "坐车需要",
                "坐车要",
                "出行时间",
                "出行需要",
                "出行要",
                "路程需要",
                "路程要",
                "通勤需要",
                "通勤要",
                "坐地铁",
                "坐公交",
                "乘车",
                "坐车",
                "地铁",
                "公交",
                "高铁",
                "出行",
                "路程",
                "路上",
                "通勤",
                "電車で",
                "バスで",
                "電車",
                "移動",
                "commute",
                "transit",
                "subway",
                "train",
                "travel",
                "bus",
            ],
            &["提前", "出发", "需要", "要", "约", "大概", "前に", "前"],
        ),
        (
            PrepKind::Drive,
            ascii || has_che || work.contains('車') || work.contains("ドライブ"),
            &[
                "开车到达需要",
                "开车到达要",
                "开车过去需要",
                "开车过去要",
                "开车去需要",
                "开车去要",
                "驾车需要",
                "驾车要",
                "开车需要",
                "开车要",
                "开车过去",
                "开车到达",
                "开车去",
                "驾车",
                "开车",
                "車で",
                "ドライブ",
                "driving",
                "drive",
            ],
            &["提前", "出发", "出行", "路上", "需要", "要", "约", "大概", "前に", "前"],
        ),
        (
            PrepKind::Walk,
            ascii
                || work.contains('走')
                || work.contains("步行")
                || work.contains("徒歩")
                || work.contains("歩いて"),
            &[
                "走过去需要",
                "走过去要",
                "步行需要",
                "步行要",
                "走路去要",
                "走路需要",
                "走路要",
                "走过去",
                "走路去",
                "步行",
                "走路",
                "徒歩で",
                "徒歩",
                "歩いて",
                "walking",
                "walk",
            ],
            &["提前", "出发", "出行", "路上", "需要", "要", "约", "大概", "前に", "前"],
        ),
        (
            PrepKind::Prep,
            ascii || work.contains("准备") || work.contains("预热") || work.contains("準備"),
            &["准备", "预热", "準備", "prepare", "prep"],
            &["提前", "会前", "需要", "要", "前に", "前"],
        ),
    ];

    for (prep_kind, may_match, keywords, prefixes) in kind_groups {
        if !may_match {
            continue;
        }
        for &kw in keywords {
            if !ascii && kw.is_ascii() {
                continue;
            }
            if let Some((start, end, mins)) =
                match_kw_with_duration(work, kw, prefixes, PREP_CANDIDATES, true)
            {
                let matched = work[start..end].to_string();
                work.replace_range(start..end, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Prep,
                    text: matched,
                });
                return (Some(mins), prep_kind);
            }
        }
    }
    (None, PrepKind::None)
}

fn extract_buffer_mins(
    work: &mut String,
    keywords: &[&str],
    prefixes: &[&str],
    kind: NlTokenKind,
    tokens: &mut Vec<NlToken>,
) -> Option<u16> {
    // 匹配形如 `提前30分钟准备`、`30分钟准备`、`30m prep`、`30 min follow-up`、`留30分钟收尾`
    const BUFFER_CANDIDATES: &[(u16, &[&str])] = &[
        (15, &["15分钟", "15分", "15m", "15 min", "15 minutes"]),
        (30, &["30分钟", "30分", "半小时", "30m", "30 min", "30 minutes"]),
        (45, &["45分钟", "45分", "45m", "45 min", "45 minutes"]),
        (60, &["60分钟", "1小时", "1時間", "60m", "1h", "1 hour"]),
    ];

    let ascii = has_ascii_alpha(work);
    for &kw in keywords {
        if !ascii && kw.is_ascii() {
            continue;
        }
        if let Some((start, end, mins)) =
            match_kw_with_duration(work, kw, prefixes, BUFFER_CANDIDATES, false)
        {
            let matched = work[start..end].to_string();
            work.replace_range(start..end, TOKEN_SEP);
            tokens.push(NlToken {
                kind,
                text: matched,
            });
            return Some(mins);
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

/// 检查并吸收紧贴日期前后出现的截止/介词修饰词（如 `周五前` / `明天截止` / `明日までに` / `due tomorrow` / `on Dec 25` / `来週の水曜の`）。
fn consume_deadline_around(work: &str, date_pos: usize, date_len: usize) -> (usize, usize, bool) {
    let mut start = date_pos;
    let mut end = date_pos + date_len;
    let mut found = false;

    let before_trim = work[..start].trim_end_matches(' ');
    for pref in ["due", "by", "before"] {
        if ends_with_ascii_ci(before_trim, pref) {
            let p_start = before_trim.len() - pref.len();
            if is_ascii_word_boundary(before_trim, p_start, before_trim.len()) {
                start = p_start;
                found = true;
                break;
            }
        }
    }
    if !found && ends_with_ascii_ci(before_trim, "on") {
        let p_start = before_trim.len() - 2;
        if is_ascii_word_boundary(before_trim, p_start, before_trim.len()) {
            start = p_start;
        }
    }

    let after = &work[end..];
    for suf in ["までに", "まで", "之前", "截止", "到期", "前"] {
        if after.starts_with(suf) {
            end += suf.len();
            found = true;
            break;
        }
    }
    if !found && after.starts_with('の') {
        end += 'の'.len_utf8();
    }
    (start, end, found)
}

fn replace_date_span(work: &mut String, pos: usize, len: usize) -> (String, bool) {
    let (s, e, deadline) = consume_deadline_around(work, pos, len);
    let matched = work[s..e].trim().trim_end_matches('の').to_string();
    work.replace_range(s..e, TOKEN_SEP);
    (matched, deadline)
}

fn extract_date(
    work: &mut String,
    today: NaiveDate,
    tokens: &mut Vec<NlToken>,
) -> (Option<NaiveDate>, bool) {
    // 1. 相对日期关键词（含中/日/英）
    let rels: [(&str, i64, bool); 23] = [
        ("大后天", 3, false),
        ("明明後日", 3, false),
        ("后天", 2, false),
        ("明後日", 2, false),
        ("あさって", 2, false),
        ("明天", 1, false),
        ("明早", 1, false),
        ("明晚", 1, false),
        ("明朝", 1, false),
        ("明晩", 1, false),
        ("今晚", 0, false),
        ("今晩", 0, false),
        ("今夜", 0, false),
        ("今天", 0, false),
        ("明日", 1, false),
        ("あした", 1, false),
        ("今日", 0, false),
        ("本日", 0, false),
        ("the day after tomorrow", 2, true),
        ("tomorrow", 1, true),
        ("today", 0, true),
        ("tonight", 0, true),
        ("tmr", 1, true),
    ];
    let ascii = has_ascii_alpha(work);
    for (kw, off, word_bound) in rels {
        if word_bound && !ascii {
            continue;
        }
        if matches!(kw, "明早" | "明朝") && work.contains(kw) {
            if let Some(pos) = work.find(kw) {
                work.replace_range(pos..pos + kw.len(), &format!("{TOKEN_SEP}早上 "));
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: if kw == "明朝" { "明日" } else { "明天" }.to_string(),
                });
                return (Some(today + Duration::days(1)), false);
            }
        } else if matches!(kw, "明晚" | "明晩") && work.contains(kw) {
            if let Some(pos) = work.find(kw) {
                work.replace_range(pos..pos + kw.len(), &format!("{TOKEN_SEP}晚上 "));
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: if kw == "明晩" { "明日" } else { "明天" }.to_string(),
                });
                return (Some(today + Duration::days(1)), false);
            }
        } else if matches!(kw, "今晚" | "今晩" | "今夜") && work.contains(kw) {
            if let Some(pos) = work.find(kw) {
                work.replace_range(pos..pos + kw.len(), &format!("{TOKEN_SEP}晚上 "));
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: if kw == "今晚" { "今天" } else { "今日" }.to_string(),
                });
                return (Some(today), false);
            }
        } else if kw == "tonight" {
            let mut search_from = 0usize;
            while let Some(pos) = find_ascii_ci_from(work, kw, search_from) {
                let end = pos + kw.len();
                if work.is_char_boundary(pos)
                    && work.is_char_boundary(end)
                    && is_ascii_word_boundary(work, pos, end)
                {
                    let (s, e, deadline) = consume_deadline_around(work, pos, kw.len());
                    let matched = work[s..e].trim().to_string();
                    work.replace_range(s..e, &format!("{TOKEN_SEP}evening "));
                    tokens.push(NlToken {
                        kind: NlTokenKind::Day,
                        text: matched,
                    });
                    return (Some(today), deadline);
                }
                search_from = end;
            }
        } else if let Some(pos) = find_ascii_ci_from(work, kw, 0) {
            let end = pos + kw.len();
            if work.is_char_boundary(pos)
                && work.is_char_boundary(end)
                && (!word_bound || is_ascii_word_boundary(work, pos, end))
            {
                let (matched, deadline) = replace_date_span(work, pos, kw.len());
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: matched,
                });
                return (Some(today + Duration::days(off)), deadline);
            }
        }
    }

    // 2. 中文星期（含下周/本周/周）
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
        if !work.contains(prefix) {
            continue;
        }
        for (d_str, wd) in zh_days {
            if let Some(pos) = find_concat2(work, prefix, d_str) {
                let (matched, deadline) = replace_date_span(work, pos, prefix.len() + d_str.len());
                tokens.push(NlToken {
                    kind: NlTokenKind::Day,
                    text: matched,
                });
                return (Some(next_weekday(today, wd, next_wk)), deadline);
            }
        }
    }

    // 3. 日语星期（含 `来週の月曜日` / `来週月曜` / `今週の金曜` / `水曜日` / `金曜`）
    if work.contains('曜') {
        let ja_days: [(&str, Weekday); 7] = [
            ("月", Weekday::Mon),
            ("火", Weekday::Tue),
            ("水", Weekday::Wed),
            ("木", Weekday::Thu),
            ("金", Weekday::Fri),
            ("土", Weekday::Sat),
            ("日", Weekday::Sun),
        ];
        for (prefix, next_wk) in [
            ("来週の", true),
            ("来週", true),
            ("今週の", false),
            ("今週", false),
            ("", false),
        ] {
            if !prefix.is_empty() && !work.contains(prefix) {
                continue;
            }
            for suffix in ["曜日", "曜"] {
                if !work.contains(suffix) {
                    continue;
                }
                for (d_str, wd) in ja_days {
                    if let Some(pos) = find_concat3(work, prefix, d_str, suffix) {
                        let len = prefix.len() + d_str.len() + suffix.len();
                        let (matched, deadline) = replace_date_span(work, pos, len);
                        tokens.push(NlToken {
                            kind: NlTokenKind::Day,
                            text: matched,
                        });
                        return (Some(next_weekday(today, wd, next_wk)), deadline);
                    }
                }
            }
        }
    }

    // 4. 英文星期
    if ascii {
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
            let mut search_from = 0usize;
            while let Some(kw_pos) = find_ascii_ci_from(work, kw, search_from) {
                let end = kw_pos + kw.len();
                if work.is_char_boundary(kw_pos)
                    && work.is_char_boundary(end)
                    && is_ascii_word_boundary(work, kw_pos, end)
                {
                    let before = &work[..kw_pos];
                    let (start, next_wk) = if ends_with_ascii_ci(before, "next ")
                        && is_ascii_word_boundary(work, kw_pos - 5, end)
                    {
                        (kw_pos - 5, true)
                    } else if ends_with_ascii_ci(before, "on ")
                        && is_ascii_word_boundary(work, kw_pos - 3, end)
                    {
                        (kw_pos - 3, false)
                    } else {
                        (kw_pos, false)
                    };
                    let (matched, deadline) = replace_date_span(work, start, end - start);
                    tokens.push(NlToken {
                        kind: NlTokenKind::Day,
                        text: matched,
                    });
                    return (Some(next_weekday(today, wd, next_wk)), deadline);
                }
                search_from = kw_pos + 1;
                while search_from < work.len() && !work.is_char_boundary(search_from) {
                    search_from += 1;
                }
            }
        }
    }

    // 5. 显式年月日 / 月日：`2027年1月5日` / `12月25日` / `12月25号` / `12/25` / `Dec 25`
    if let Some((y_opt, m, d, matched)) = find_month_day(work) {
        let cand_opt = if let Some(year) = y_opt {
            NaiveDate::from_ymd_opt(year, m, d)
        } else {
            let threshold = today - Duration::days(30);
            let mut found = None;
            for offset in 0..=8 {
                if let Some(cand) = NaiveDate::from_ymd_opt(today.year() + offset, m, d)
                    && cand >= threshold
                {
                    found = Some(cand);
                    break;
                }
            }
            found
        };
        if let Some(cand) = cand_opt
            && let Some(pos) = work.find(&matched)
        {
            let (tok_txt, deadline) = replace_date_span(work, pos, matched.len());
            tokens.push(NlToken {
                kind: NlTokenKind::Day,
                text: tok_txt,
            });
            return (Some(cand), deadline);
        }
    }

    (None, false)
}

fn find_month_day(s: &str) -> Option<(Option<i32>, u32, u32, String)> {
    // 匹配 `(YYYY年)?M月D(日|号)?`（扫描全部 `'月'` 出现位置，跳过前导词如「月报」与溢出数字）
    for (m_idx, ch) in s.char_indices() {
        if ch != '月' {
            continue;
        }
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
            let (Ok(month), Ok(day)) = (m_digits.parse::<u32>(), d_digits.parse::<u32>()) else {
                continue;
            };
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                let tail = &after[d_digits.len()..];
                let suffix = if tail.starts_with('日') {
                    "日"
                } else if tail.starts_with('号') {
                    "号"
                } else {
                    ""
                };
                // 检查前面是否带有 `YYYY年`
                let before_m = &before[..before.len() - m_digits.len()];
                if let Some(stripped_y) = before_m.strip_suffix('年') {
                    let y_digits: String = stripped_y
                        .chars()
                        .rev()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    if y_digits.len() == 4
                        && let Ok(year) = y_digits.parse::<i32>()
                    {
                        return Some((
                            Some(year),
                            month,
                            day,
                            format!("{y_digits}年{m_digits}月{d_digits}{suffix}"),
                        ));
                    }
                }
                return Some((None, month, day, format!("{m_digits}月{d_digits}{suffix}")));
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
                let (Ok(month), Ok(day)) = (m_digits.parse::<u32>(), d_digits.parse::<u32>())
                else {
                    continue;
                };
                if (1..=12).contains(&month) && (1..=31).contains(&day) {
                    return Some((None, month, day, format!("{m_digits}/{d_digits}")));
                }
            }
        }
    }
    // 匹配英文 `Dec 25` / `December 25`
    if has_ascii_alpha(s) {
        let en_months: [(&str, u32); 23] = [
            ("january", 1),
            ("february", 2),
            ("march", 3),
            ("april", 4),
            ("june", 6),
            ("july", 7),
            ("august", 8),
            ("september", 9),
            ("october", 10),
            ("november", 11),
            ("december", 12),
            ("jan", 1),
            ("feb", 2),
            ("mar", 3),
            ("apr", 4),
            ("may", 5),
            ("jun", 6),
            ("jul", 7),
            ("aug", 8),
            ("sep", 9),
            ("oct", 10),
            ("nov", 11),
            ("dec", 12),
        ];
        for (m_name, month) in en_months {
            let mut search_from = 0usize;
            while let Some(pos) = find_ascii_ci_from(s, m_name, search_from) {
                let end = pos + m_name.len();
                if s.is_char_boundary(pos)
                    && s.is_char_boundary(end)
                    && is_ascii_word_boundary(s, pos, end)
                {
                    let after = &s[end..];
                    let trimmed = after.trim_start();
                    let ws_len = after.len() - trimmed.len();
                    let d_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
                    if d_len > 0
                        && let Ok(day) = trimmed[..d_len].parse::<u32>()
                        && (1..=31).contains(&day)
                    {
                        let matched = &s[pos..end + ws_len + d_len];
                        return Some((None, month, day, matched.to_string()));
                    }
                }
                search_from = end;
            }
        }
    }
    None
}

fn extract_time(
    work: &mut String,
    tokens: &mut Vec<NlToken>,
) -> (Option<TimeConstraint>, Option<u16>) {
    let ascii = has_ascii_alpha(work);
    // 0. 特殊单点词汇：`正午` / `noon` / `midnight`
    for (kw, mins, word_bound) in [
        ("正午", 12 * 60_u16, false),
        ("noon", 12 * 60_u16, true),
        ("midnight", 0_u16, true),
    ] {
        if word_bound && !ascii {
            continue;
        }
        if let Some(pos) = find_ascii_ci_from(work, kw, 0) {
            let end = pos + kw.len();
            if work.is_char_boundary(pos)
                && work.is_char_boundary(end)
                && (!word_bound || is_ascii_word_boundary(work, pos, end))
            {
                let matched = work[pos..end].to_string();
                replace_time_span(work, &matched);
                tokens.push(NlToken {
                    kind: NlTokenKind::Time,
                    text: matched,
                });
                return (Some(TimeConstraint::Exact(mins)), None);
            }
        }
    }

    // 1. 先检查时段修饰词（中/日/英）以便校正 12 小时制点钟
    let mut period: Option<(PeriodKind, String)> = None;
    let period_table: [(&str, PeriodKind, bool); 23] = [
        ("in the morning", PeriodKind::Morning, true),
        ("in the afternoon", PeriodKind::Afternoon, true),
        ("in the evening", PeriodKind::Evening, true),
        ("morning", PeriodKind::Morning, true),
        ("afternoon", PeriodKind::Afternoon, true),
        ("evening", PeriodKind::Evening, true),
        ("清晨", PeriodKind::EarlyMorning, false),
        ("早上", PeriodKind::EarlyMorning, false),
        ("早朝", PeriodKind::EarlyMorning, false),
        ("上午", PeriodKind::Morning, false),
        ("午前中", PeriodKind::Morning, false),
        ("午前", PeriodKind::Morning, false),
        ("中午", PeriodKind::Noon, false),
        ("お昼", PeriodKind::Noon, false),
        ("昼", PeriodKind::Noon, false),
        ("下午", PeriodKind::Afternoon, false),
        ("午後", PeriodKind::Afternoon, false),
        ("傍晚", PeriodKind::Evening, false),
        ("夕方", PeriodKind::Evening, false),
        ("晚上", PeriodKind::Evening, false),
        ("夜", PeriodKind::Evening, false),
        ("晩", PeriodKind::Evening, false),
        ("朝", PeriodKind::EarlyMorning, false),
    ];
    for (kw, kind, word_bound) in period_table {
        if word_bound && !ascii {
            continue;
        }
        if kw == "朝" {
            // 仅在后面紧跟数字/空白或处于句界时识别日语「朝」，避免误拆「朝食 / 朝ごはん」
            if let Some(pos) = work.find('朝') {
                let after = &work[pos + '朝'.len_utf8()..];
                if after.starts_with('食') || after.starts_with("ご") {
                    continue;
                }
            }
        }
        if kw == "昼" {
            // 避免误拆「昼食 / 昼ごはん / 昼休み」
            if let Some(pos) = work.find('昼') {
                let after = &work[pos + '昼'.len_utf8()..];
                if after.starts_with('食') || after.starts_with("ご") || after.starts_with('休') {
                    continue;
                }
            }
        }
        if kw == "夜" {
            // 避免误拆「深夜 / 熬夜 / 午夜 / 半夜 / 夜宵 / 夜班」
            if let Some(pos) = work.find('夜') {
                let prev = work[..pos].chars().next_back();
                let after = &work[pos + '夜'.len_utf8()..];
                if matches!(prev, Some('深' | '熬' | '午' | '半' | '昨' | '前' | '黑'))
                    || after.starts_with('宵')
                    || after.starts_with('班')
                    || after.starts_with('景')
                    || after.starts_with('晚')
                {
                    continue;
                }
            }
        }
        let matched = if word_bound {
            replace_ci_word(work, kw)
        } else {
            replace_ci(work, kw)
        };
        if let Some(m) = matched {
            period = Some((kind, m));
            break;
        }
    }

    let period_kind = period.as_ref().map(|(k, _)| *k);
    let is_pm = matches!(
        period_kind,
        Some(PeriodKind::Afternoon | PeriodKind::Evening)
    );
    let is_noon = matches!(period_kind, Some(PeriodKind::Noon));

    // 2. 检查精确冒号范围 `14:00-15:30` / `10:00~11:30` / `14:00から16:00まで` / `2:30到4:00`
    if let Some((s_min, e_min, matched)) = find_colon_time_range(work, is_pm, is_noon) {
        replace_time_span(work, &matched);
        let label = match &period {
            Some((_, p_txt)) => format!("{p_txt}{matched}"),
            None => matched,
        };
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: label,
        });
        let dur = e_min.saturating_sub(s_min);
        return (Some(TimeConstraint::Exact(s_min)), (dur >= 15).then_some(dur));
    }

    // 3. 检查口语精确范围 `下午2点到4点` / `午後2時から4時まで` / `2pm to 4pm` / `10時〜12時`
    if let Some((s_min, e_min, matched)) = find_spoken_time_range(work, is_pm, is_noon) {
        replace_time_span(work, &matched);
        let label = match &period {
            Some((_, p_txt)) => format!("{p_txt}{matched}"),
            None => matched,
        };
        tokens.push(NlToken {
            kind: NlTokenKind::Time,
            text: label,
        });
        let dur = e_min.saturating_sub(s_min);
        return (Some(TimeConstraint::Exact(s_min)), (dur >= 15).then_some(dur));
    }

    // 4. 检查单个冒号时刻 `12:30` / `12:30pm` / `3:30 pm` / `14:30` / `9:00`
    if let Some((s_min, matched)) = find_single_colon_time(work, is_pm, is_noon) {
        replace_time_span(work, &matched);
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

    // 5. 检查中文/日语/英文点钟：`3点半` / `15点` / `十点` / `午後3時に` / `14時30分` / `at 3pm`
    if let Some((s_min, matched)) = find_spoken_time(work, is_pm, is_noon) {
        replace_time_span(work, &matched);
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

    // 6. 无精确时刻，则按模糊时段窗口返回（触发智能寻位）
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

fn adjust_12h(mut h: u16, is_pm: bool, is_noon: bool) -> u16 {
    if (is_pm && (1..=11).contains(&h)) || (is_noon && (1..=3).contains(&h)) {
        h += 12;
    }
    h.min(23)
}

fn find_colon_time_range(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, u16, String)> {
    for sep in ["到", "至", "から", "〜", "～", " to ", "-", "–", "—", "~"] {
        let mut search_from = 0usize;
        while let Some(rel) = s[search_from..].find(sep) {
            let pos = search_from + rel;
            let left = &s[..pos];
            let right = &s[pos + sep.len()..];
            if let Some((ls, ltxt, l_ws)) = find_trailing_colon_time(left, is_pm, is_noon)
                && let Some((mut rs, rtxt, r_ws)) =
                    find_leading_colon_time(right, is_pm || ls >= 12 * 60, false)
                {
                    if rs <= ls {
                        if ls >= 18 * 60 && rs <= 4 * 60 {
                            // 深夜跨午夜区间：`23:00-01:00` → `23:00..+1:00`
                            rs += 24 * 60;
                        } else if rs + 12 * 60 <= 24 * 60 {
                            rs += 12 * 60;
                        }
                    }
                    if rs > ls {
                        return Some((ls, rs, format!("{ltxt}{l_ws}{sep}{r_ws}{rtxt}")));
                    }
                }
            search_from = pos + sep.len();
        }
    }
    None
}

fn find_trailing_colon_time(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, String, String)> {
    let trimmed = s.trim_end();
    let ws = s[trimmed.len()..].to_string();
    let colon = trimmed.rfind([':', '：'])?;
    let before = &trimmed[..colon];
    let h_str: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let sep = trimmed[colon..].chars().next()?;
    let after = &trimmed[colon + sep.len_utf8()..];
    if h_str.is_empty() || after.len() != 2 || !after.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let h: u16 = h_str.parse().ok()?;
    let m: u16 = after.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some((
        adjust_12h(h, is_pm, is_noon) * 60 + m,
        format!("{h_str}{sep}{after}"),
        ws,
    ))
}

fn find_leading_colon_time(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, String, String)> {
    let trimmed = s.trim_start();
    let ws = s[..s.len() - trimmed.len()].to_string();
    let mut rest_in = trimmed;
    let mut pref_txt = String::new();
    let mut next_day = false;
    for pkw in ["次日凌晨", "第二天凌晨", "次日", "第二天", "翌日", "翌", "凌晨"] {
        if let Some(after_p) = rest_in.strip_prefix(pkw) {
            pref_txt = pkw.to_string();
            rest_in = after_p.trim_start();
            next_day = true;
            break;
        }
    }
    let h_str: String = rest_in.chars().take_while(|c| c.is_ascii_digit()).collect();
    if h_str.is_empty() {
        return None;
    }
    let rest = &rest_in[h_str.len()..];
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
    // 24小时制前导零（如 `01:00` / `00:30`）或显式 `次日`/`翌` 不再按 12 小时制加 12
    let eff_pm = is_pm && !next_day && !h_str.starts_with('0');
    let base = if next_day {
        24 * 60 + h * 60 + m
    } else {
        adjust_12h(h, eff_pm, is_noon) * 60 + m
    };
    Some((base, format!("{pref_txt}{h_str}{sep}{m_str}"), ws))
}

/// 匹配口语化时间区间：`2点到4点`、`下午2点到4点`、`午後2時から4時まで`、`10時〜12時`、`2pm to 4pm`
fn find_spoken_time_range(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, u16, String)> {
    for sep in ["到", "至", "から", "〜", "～", " to ", "-", "–", "—", "~"] {
        let mut search_from = 0usize;
        while let Some(rel) = s[search_from..].find(sep) {
            let pos = search_from + rel;
            let left = &s[..pos];
            let right = &s[pos + sep.len()..];
            if let Some((ls, ltxt, l_ws)) = find_trailing_spoken_time(left, is_pm, is_noon)
                && let Some((mut rs, rtxt, r_ws, r_has_explicit_ampm)) =
                    find_leading_spoken_time(right, is_pm || ls >= 12 * 60, false)
                {
                    if !r_has_explicit_ampm && rs <= ls {
                        if ls >= 18 * 60 && rs <= 4 * 60 {
                            rs += 24 * 60;
                        } else if rs + 12 * 60 <= 24 * 60 {
                            rs += 12 * 60;
                        }
                    }
                    if rs > ls {
                        return Some((ls, rs, format!("{ltxt}{l_ws}{sep}{r_ws}{rtxt}")));
                    }
                }
            search_from = pos + sep.len();
        }
    }
    None
}

fn parse_spoken_minutes(after: &str) -> (u16, String) {
    if after.starts_with('半') {
        return (30, "半".to_string());
    }
    if after.starts_with("一刻") {
        return (15, "一刻".to_string());
    }
    if after.starts_with("三刻") {
        return (45, "三刻".to_string());
    }
    let md: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    if md.is_empty() {
        return (0, String::new());
    }
    let tail = &after[md.len()..];
    // 关键保护：防止「下午2点2小时研讨会」把「2小时」里的 `2` 误吃成分钟！
    let next_is_duration_unit = tail.starts_with("小时")
        || tail.starts_with("个小时")
        || tail.starts_with("時間")
        || tail.starts_with("天")
        || tail.starts_with("周")
        || tail.starts_with("月")
        || tail.starts_with("个")
        || tail.starts_with("h")
        || tail.starts_with("H")
        || tail.starts_with("hr");
    if next_is_duration_unit {
        return (0, String::new());
    }
    let has_fen = tail.starts_with('分') && !tail.starts_with("分钟");
    // 只有显式带「分」（如 `2点5分` / `2点30分`）或恰好 2 位数字（如 `2点30`）才视为分钟
    if has_fen || (md.len() == 2 && !tail.starts_with("分钟")) {
        let mv: u16 = md.parse().unwrap_or(0).min(59);
        let f = if has_fen { "分" } else { "" };
        return (mv, format!("{md}{f}"));
    }
    (0, String::new())
}

fn find_trailing_spoken_time(
    s: &str,
    is_pm: bool,
    is_noon: bool,
) -> Option<(u16, String, String)> {
    let trimmed = s.trim_end();
    let ws = s[trimmed.len()..].to_string();

    // 情况 A：中文/日语点钟结尾（`2点` / `9点半` / `14点30` / `14時` / `14時30分`，排除 `1時間` 时长）
    for unit in ['点', '時'] {
        if let Some(pos) = trimmed.rfind(unit) {
            let after = &trimmed[pos + unit.len_utf8()..];
            if unit == '時' && after.starts_with('間') {
                continue;
            }
            let (m, m_raw) = parse_spoken_minutes(after);
            if after == m_raw {
                let before = &trimmed[..pos];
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
                    return Some((
                        adjust_12h(h, is_pm, is_noon) * 60 + m,
                        format!("{h_raw}{unit}{m_raw}"),
                        ws,
                    ));
                }
            }
        }
    }

    // 情况 B：英文 `2pm` / `2:30pm` / `9am`
    for (suffix, pm) in [("pm", true), ("am", false)] {
        if ends_with_ascii_ci(trimmed, suffix) {
            let raw_suf = &trimmed[trimmed.len() - 2..];
            let head = &trimmed[..trimmed.len() - 2];
            if let Some((hm, htxt)) = parse_trailing_en_ampm_head(head, pm) {
                return Some((hm, format!("{htxt}{raw_suf}"), ws));
            }
        }
    }
    None
}

fn find_leading_spoken_time(
    s: &str,
    default_pm: bool,
    is_noon: bool,
) -> Option<(u16, String, String, bool)> {
    let trimmed = s.trim_start();
    let ws = s[..s.len() - trimmed.len()].to_string();

    // 右侧可选时段/跨日修饰（如 `上午10点到下午2点`、`晚上11点到次日1点`、`23時から翌1時まで`）
    let mut rest = trimmed;
    let mut pref_txt = String::new();
    let mut eff_pm = default_pm;
    let mut explicit_ampm = false;
    let mut next_day_offset = 0u16;
    for (pkw, pm_flag, next_day) in [
        ("次日凌晨", false, true),
        ("第二天凌晨", false, true),
        ("次日", false, true),
        ("第二天", false, true),
        ("翌日", false, true),
        ("翌", false, true),
        ("凌晨", false, true),
        ("下午", true, false),
        ("晚上", true, false),
        ("傍晚", true, false),
        ("午後", true, false),
        ("上午", false, false),
        ("早上", false, false),
        ("午前", false, false),
        ("中午", false, false),
    ] {
        if let Some(after_p) = rest.strip_prefix(pkw) {
            pref_txt = pkw.to_string();
            rest = after_p;
            eff_pm = pm_flag;
            explicit_ampm = true;
            if next_day {
                next_day_offset = 24 * 60;
            }
            break;
        }
    }

    // 情况 A：中文/日语点钟（`4点` / `4点半` / `16時` / `次日1点`）
    let h_digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let (h_opt, h_raw, after_h) = if !h_digits.is_empty() {
        (
            h_digits.parse::<u16>().ok(),
            h_digits.clone(),
            &rest[h_digits.len()..],
        )
    } else {
        parse_leading_zh_hour(rest)
    };
    if let Some(h) = h_opt.filter(|&h| h <= 23)
        && let Some(unit) = after_h.chars().next().filter(|&c| c == '点' || c == '時') {
            let after_u = &after_h[unit.len_utf8()..];
            if !(unit == '時' && after_u.starts_with('間')) {
                let (m, m_raw) = parse_spoken_minutes(after_u);
                let base_mins = if next_day_offset > 0 {
                    let adj_h = if h == 12 { 0 } else { h };
                    next_day_offset + adj_h * 60 + m
                } else {
                    adjust_12h(h, eff_pm, is_noon) * 60 + m
                };
                return Some((
                    base_mins,
                    format!("{pref_txt}{h_raw}{unit}{m_raw}"),
                    ws,
                    explicit_ampm,
                ));
            }
        }

    // 情况 B：英文 `4pm` / `4:30pm` / `11am`
    if !h_digits.is_empty()
        && let Ok(h) = h_digits.parse::<u16>() {
            let mut cursor = &rest[h_digits.len()..];
            let mut m = 0u16;
            let mut min_part = String::new();
            if let Some(c) = cursor.chars().next().filter(|&c| c == ':' || c == '：') {
                let after_c = &cursor[c.len_utf8()..];
                let md: String = after_c.chars().take(2).collect();
                if md.len() == 2 && md.chars().all(|ch| ch.is_ascii_digit()) {
                    m = md.parse().unwrap_or(0).min(59);
                    min_part = format!("{c}{md}");
                    cursor = &after_c[2..];
                }
            }
            for (suf, pm) in [("pm", true), ("am", false)] {
                if starts_with_ascii_ci(cursor, suf)
                    && cursor[2..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_ascii_alphanumeric())
                    && (1..=12).contains(&h) {
                        let adj = if pm {
                            if h == 12 { 12 } else { h + 12 }
                        } else if h == 12 {
                            0
                        } else {
                            h
                        };
                        let raw_suf = &cursor[..2];
                        return Some((
                            adj * 60 + m,
                            format!("{pref_txt}{h_digits}{min_part}{raw_suf}"),
                            ws,
                            true,
                        ));
                    }
            }
        }
    None
}

fn parse_trailing_en_ampm_head(head: &str, pm: bool) -> Option<(u16, String)> {
    // 支持 `2:30` 或 `2`
    if let Some(colon) = head.rfind(':') {
        let m_str = &head[colon + 1..];
        if m_str.len() == 2 && m_str.chars().all(|c| c.is_ascii_digit()) {
            let before = &head[..colon];
            let h_str: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if let (Ok(h), Ok(m)) = (h_str.parse::<u16>(), m_str.parse::<u16>())
                && (1..=12).contains(&h) && m <= 59 {
                    let adj = if pm {
                        if h == 12 { 12 } else { h + 12 }
                    } else if h == 12 {
                        0
                    } else {
                        h
                    };
                    return Some((adj * 60 + m, format!("{h_str}:{m_str}")));
                }
        }
    }
    let digits: String = head
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if let Ok(h) = digits.parse::<u16>()
        && (1..=12).contains(&h) {
            let adj = if pm {
                if h == 12 { 12 } else { h + 12 }
            } else if h == 12 {
                0
            } else {
                h
            };
            return Some((adj * 60, digits));
        }
    None
}

fn find_single_colon_time(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, String)> {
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
                let (Ok(h), Ok(m)) = (h_str.parse::<u16>(), m_str.parse::<u16>()) else {
                    continue;
                };
                if h <= 23 && m <= 59 {
                    // 检查紧随冒号时刻之后的 `pm` / `am`（如 `12:30pm` / `3:30 pm`）
                    let rest = &after[2..];
                    let rest_trim = rest.trim_start_matches(' ');
                    let ws_len = rest.len() - rest_trim.len();
                    for (suf, pm) in [("pm", true), ("am", false)] {
                        if starts_with_ascii_ci(rest_trim, suf)
                            && rest_trim[2..]
                                .chars()
                                .next()
                                .is_none_or(|c| !c.is_ascii_alphanumeric())
                            && (1..=12).contains(&h)
                        {
                            let adj = if pm {
                                if h == 12 { 12 } else { h + 12 }
                            } else if h == 12 {
                                0
                            } else {
                                h
                            };
                            let raw_tail = &rest[..ws_len + 2];
                            return Some((adj * 60 + m, format!("{h_str}{ch}{m_str}{raw_tail}")));
                        }
                    }
                    return Some((
                        adjust_12h(h, is_pm, is_noon) * 60 + m,
                        format!("{h_str}{ch}{m_str}"),
                    ));
                }
            }
        }
    }
    None
}

fn find_spoken_time(s: &str, is_pm: bool, is_noon: bool) -> Option<(u16, String)> {
    // 匹配 `14点30` / `3点半` / `9点` / `15時30分` / `10時`（绝不误吞 `2点2小时` 中的 `2小时`）
    for unit in ['点', '時'] {
        let mut search_from = 0usize;
        while let Some(rel) = s[search_from..].find(unit) {
            let pos = search_from + rel;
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
                if unit == '時' && after.starts_with('間') {
                    search_from = pos + unit.len_utf8();
                    continue;
                }
                let (m, m_raw) = parse_spoken_minutes(after);
                return Some((
                    adjust_12h(h, is_pm, is_noon) * 60 + m,
                    format!("{h_raw}{unit}{m_raw}"),
                ));
            }
            search_from = pos + unit.len_utf8();
        }
    }
    // 英文 `3pm` / `3:30pm` / `9am` 与 `at <hour>`（如 `Dinner tonight at 7`）
    if has_ascii_alpha(s) {
        for (suffix, pm) in [("pm", true), ("am", false)] {
            let mut search_from = 0usize;
            while let Some(pos) = find_ascii_ci_from(s, suffix, search_from) {
                let end = pos + 2;
                let after_ok = s[end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
                if s.is_char_boundary(pos) && after_ok {
                    let before = &s[..pos];
                    if let Some((hm, htxt)) = parse_trailing_en_ampm_head(before, pm) {
                        let raw_suffix = &s[pos..end];
                        return Some((hm, format!("{htxt}{raw_suffix}")));
                    }
                }
                search_from = end;
            }
        }
        let mut search_from = 0usize;
        while let Some(pos) = find_ascii_ci_from(s, "at ", search_from) {
            let before_ok = pos == 0
                || s[..pos]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
            let after_at = &s[pos + 3..];
            let trimmed = after_at.trim_start_matches(' ');
            let ws_len = after_at.len() - trimmed.len();
            let d_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
            if before_ok && d_len > 0 && d_len <= 2 {
                let rest = &trimmed[d_len..];
                let sep_ok = {
                    let mut chars = rest.chars();
                    match chars.next() {
                        None => true,
                        Some('\u{001F}') => true,
                        Some(c) if c.is_whitespace() => true,
                        Some(';' | '!' | '?') => true,
                        Some(',' | '.') => chars
                            .next()
                            .is_none_or(|n| n == '\u{001F}' || n.is_whitespace()),
                        Some(_) => false,
                    }
                };
                let next_word = rest
                    .trim_start()
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or("");
                let is_duration_or_ordinal = [
                    "hours", "hour", "hrs", "hr", "minutes", "minute", "mins", "min", "days",
                    "day", "st", "nd", "rd", "th",
                ]
                .iter()
                .any(|w| next_word.eq_ignore_ascii_case(w));
                if sep_ok
                    && !is_duration_or_ordinal
                    && let Ok(h) = trimmed[..d_len].parse::<u16>()
                    && (1..=23).contains(&h)
                {
                    let end = pos + 3 + ws_len + d_len;
                    return Some((adjust_12h(h, is_pm, is_noon) * 60, s[pos..end].to_string()));
                }
            }
            search_from = pos + 3;
        }
    }
    None
}

fn parse_leading_zh_hour(s: &str) -> (Option<u16>, String, &str) {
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
        if let Some(rest) = s.strip_prefix(w) {
            return (Some(v), w.to_string(), rest);
        }
    }
    (None, String::new(), s)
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
    let ascii = has_ascii_alpha(work);
    let presets: [(&str, u16, bool); 33] = [
        ("一个半小时", 90, false),
        ("1个半小时", 90, false),
        ("1.5小时", 90, false),
        ("1時間半", 90, false),
        ("1.5時間", 90, false),
        ("2時間半", 150, false),
        ("an hour and a half", 90, true),
        ("1.5 hours", 90, true),
        ("1.5h", 90, true),
        ("1h30m", 90, true),
        ("半小时", 30, false),
        ("半个小时", 30, false),
        ("半時間", 30, false),
        ("half an hour", 30, true),
        ("a half hour", 30, true),
        ("两个小时", 120, false),
        ("两小时", 120, false),
        ("2个小时", 120, false),
        ("2小时", 120, false),
        ("2時間", 120, false),
        ("2 hours", 120, true),
        ("2 hrs", 120, true),
        ("2h", 120, true),
        ("三个小时", 180, false),
        ("3小时", 180, false),
        ("3時間", 180, false),
        ("3 hours", 180, true),
        ("3h", 180, true),
        ("一个小时", 60, false),
        ("一小时", 60, false),
        ("1小时", 60, false),
        ("1時間", 60, false),
        ("an hour", 60, true),
    ];
    for (pat, mins, wb) in presets {
        if wb && !ascii {
            continue;
        }
        if let Some(m) = replace_duration_span(work, pat, wb) {
            tokens.push(NlToken {
                kind: NlTokenKind::Duration,
                text: m,
            });
            return Some(mins);
        }
    }
    for (pat, mins, wb) in [
        ("1 hour", 60, true),
        ("1 hr", 60, true),
        ("1h", 60, true),
        ("90分钟", 90, false),
        ("90分間", 90, false),
        ("90分", 90, false),
        ("90 minutes", 90, true),
        ("90 mins", 90, true),
        ("90m", 90, true),
        ("45分钟", 45, false),
        ("45分間", 45, false),
        ("45分", 45, false),
        ("45 minutes", 45, true),
        ("45 mins", 45, true),
        ("45m", 45, true),
        ("30分钟", 30, false),
        ("30分間", 30, false),
        ("30分", 30, false),
        ("30 minutes", 30, true),
        ("30 mins", 30, true),
        ("30m", 30, true),
        ("15分钟", 15, false),
        ("15分間", 15, false),
        ("15分", 15, false),
        ("15 minutes", 15, true),
        ("15 mins", 15, true),
        ("15m", 15, true),
    ] {
        if wb && !ascii {
            continue;
        }
        if let Some(m) = replace_duration_span(work, pat, wb) {
            tokens.push(NlToken {
                kind: NlTokenKind::Duration,
                text: m,
            });
            return Some(mins);
        }
    }

    // 通用动态时长匹配：`<N(.5)>小时` / `<N>个小时` / `<N>時間` / `<N>分钟` / `<N>分間` / `<N> hours` / `<N> mins`
    for (unit, mult, word_bound) in [
        ("个小时", 60.0_f32, false),
        ("小时", 60.0_f32, false),
        ("時間", 60.0_f32, false),
        ("分钟", 1.0_f32, false),
        ("分間", 1.0_f32, false),
        (" hours", 60.0_f32, true),
        (" hour", 60.0_f32, true),
        (" hrs", 60.0_f32, true),
        (" hr", 60.0_f32, true),
        (" minutes", 1.0_f32, true),
        (" minute", 1.0_f32, true),
        (" mins", 1.0_f32, true),
        (" min", 1.0_f32, true),
        ("h", 60.0_f32, true),
        ("m", 1.0_f32, true),
    ] {
        if word_bound && !ascii {
            continue;
        }
        let mut search_from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, unit, search_from) {
            let end = pos + unit.len();
            if work.is_char_boundary(pos)
                && work.is_char_boundary(end)
                && (!word_bound
                    || work[end..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_ascii_alphanumeric()))
            {
                let before = &work[..pos];
                let num_bytes = before
                    .bytes()
                    .rev()
                    .take_while(|b| b.is_ascii_digit() || *b == b'.')
                    .count();
                if num_bytes > 0 {
                    let num_str = &before[before.len() - num_bytes..];
                    if let Ok(v) = num_str.parse::<f32>() {
                        let mins = (v * mult).round() as u16;
                        if (10..=8 * 60).contains(&mins) {
                            let matched = format!("{num_str}{}", &work[pos..end]);
                            if let Some(m) = replace_duration_span(work, &matched, word_bound) {
                                tokens.push(NlToken {
                                    kind: NlTokenKind::Duration,
                                    text: m,
                                });
                                return Some(mins);
                            }
                        }
                    }
                }
            }
            search_from = end;
        }
    }
    None
}

fn is_loc_stop_char(c: char) -> bool {
    c == '\u{001F}' || c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '。' | '、')
}

/// 抽取地点信息：`地点：xxx` / `場所：xxx` / `@星巴克` / 中文 `在星巴克开会` / 日语 `スターバックスで会議` / 英文 `at Starbucks`
fn extract_location(work: &mut String, tokens: &mut Vec<NlToken>) -> Option<String> {
    // 1. 显式 `地点：xxx` / `位置：xxx` / `地址：xxx` / `場所：xxx`
    for cue in ["地点：", "地点:", "位置：", "位置:", "地址：", "地址:", "場所：", "場所:"] {
        if let Some(pos) = work.find(cue) {
            let after = work[pos + cue.len()..].trim_start_matches(' ');
            let loc: String = after.chars().take_while(|&c| !is_loc_stop_char(c)).collect();
            if !loc.is_empty() {
                let ws_len = work[pos + cue.len()..].len() - after.len();
                let total_len = cue.len() + ws_len + loc.len();
                work.replace_range(pos..pos + total_len, TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Location,
                    text: loc.clone(),
                });
                return Some(loc);
            }
        }
    }

    // 2. `@地点`
    if let Some(pos) = work.find('@') {
        let before_ok = work[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        if before_ok {
            let after = &work[pos + 1..];
            let loc: String = after.chars().take_while(|&c| !is_loc_stop_char(c)).collect();
            if !loc.is_empty() {
                work.replace_range(pos..pos + 1 + loc.len(), TOKEN_SEP);
                tokens.push(NlToken {
                    kind: NlTokenKind::Location,
                    text: format!("@{loc}"),
                });
                return Some(loc);
            }
        }
    }

    // 3. 中文 `在<地点>`（防误拆 `在线` / `现在` / `正在` / `存在` / `实在` / `自在`）
    let mut search_from = 0usize;
    while let Some(rel) = work[search_from..].find('在') {
        let pos = search_from + rel;
        let prev_ch = work[..pos].chars().next_back();
        let after = &work[pos + '在'.len_utf8()..];
        let skip_non_loc = matches!(prev_ch, Some('现' | '正' | '存' | '实' | '自'))
            || after.starts_with('线')
            || after.starts_with('哪')
            || after.starts_with('这')
            || after.starts_with('那')
            || after.is_empty();
        if skip_non_loc {
            search_from = pos + '在'.len_utf8();
            continue;
        }

        let chunk_len = after.find(is_loc_stop_char).unwrap_or(after.len());
        let chunk = &after[..chunk_len];
        if chunk.is_empty() {
            search_from = pos + '在'.len_utf8();
            continue;
        }

        let split_byte = find_zh_location_verb_split(chunk);
        let loc_slice = match split_byte {
            Some(b) if b > 0 => &chunk[..b],
            _ => chunk,
        };
        let loc_chars = loc_slice.chars().count();
        if (1..=16).contains(&loc_chars) {
            let loc = loc_slice.to_string();
            let remove_end = pos + '在'.len_utf8() + loc_slice.len();
            work.replace_range(pos..remove_end, TOKEN_SEP);
            tokens.push(NlToken {
                kind: NlTokenKind::Location,
                text: format!("在{loc}"),
            });
            return Some(loc);
        }
        search_from = pos + '在'.len_utf8();
    }

    // 4. 日语 `<場所>で`（如 `スターバックスで会議` / `会議室Aでレビュー` / `渋谷のカフェでランチ`）
    if let Some((start, end, loc)) = find_ja_de_location(work) {
        work.replace_range(start..end, TOKEN_SEP);
        tokens.push(NlToken {
            kind: NlTokenKind::Location,
            text: format!("{loc}で"),
        });
        return Some(loc);
    }

    // 5. 英文 `at <Place>`（遇边界哨兵 `\u{001F}` / 标点 / 介词即停，彻底防止吞掉 `tomorrow at 3pm for 2 hours`！）
    if has_ascii_alpha(work) {
        let mut en_from = 0usize;
        while let Some(pos) = find_ascii_ci_from(work, "at ", en_from) {
            let boundary_before = pos == 0
                || work[..pos]
                    .chars()
                    .next_back()
                    .is_none_or(|c| c == '\u{001F}' || c.is_whitespace());
            if work.is_char_boundary(pos) && boundary_before {
                let after = work[pos + 3..].trim_start_matches(' ');
                let ws_len = work[pos + 3..].len() - after.len();
                let seg_end = after
                    .find(['\u{001F}', ',', ';', '.', '\n'])
                    .unwrap_or(after.len());
                let seg = after[..seg_end].trim_end();
                // 遇到下一个英文介词或时间/重复引导词停止
                const EN_STOP_WORDS: &[&str] = &[
                    "for", "from", "on", "by", "due", "with", "every", "tomorrow", "today", "next",
                    "in", "at",
                ];
                let mut words: Vec<&str> = Vec::new();
                let mut taken_bytes = 0usize;
                for part in seg.split(' ') {
                    if part.is_empty() {
                        if taken_bytes > 0 {
                            taken_bytes += 1;
                        }
                        continue;
                    }
                    if EN_STOP_WORDS.iter().any(|sw| sw.eq_ignore_ascii_case(part))
                        || words.len() >= 4
                    {
                        break;
                    }
                    if !words.is_empty() {
                        taken_bytes += 1;
                    }
                    taken_bytes += part.len();
                    words.push(part);
                }
                if !words.is_empty() {
                    let loc = words.join(" ");
                    let pure_numeric = loc.bytes().all(|b| b.is_ascii_digit());
                    let remove_end = (pos + 3 + ws_len + taken_bytes).min(work.len());
                    if !pure_numeric && work.is_char_boundary(remove_end) {
                        work.replace_range(pos..remove_end, TOKEN_SEP);
                        tokens.push(NlToken {
                            kind: NlTokenKind::Location,
                            text: format!("at {loc}"),
                        });
                        return Some(loc);
                    }
                }
            }
            en_from = pos + 3;
        }
    }

    None
}

fn find_ja_de_location(work: &str) -> Option<(usize, usize, String)> {
    const NON_LOC_JA: &[&str] = &[
        "あと",
        "す",
        "ま",
        "の",
        "け",
        "みんな",
        "一人",
        "ひとり",
        "二人",
        "ふたり",
        "自分",
        "ここ",
        "そこ",
        "あそこ",
        "どこ",
        "何",
        "なん",
        "これ",
        "それ",
        "あれ",
        "無料",
        "有料",
        "英語",
        "日本語",
        "中国語",
    ];
    let mut search_from = 0usize;
    while let Some(rel) = work[search_from..].find('で') {
        let de_pos = search_from + rel;
        let after_de = &work[de_pos + 'で'.len_utf8()..];
        // 跳过 `です` / `でし` / `でき` / `でも` / `では`
        if after_de.starts_with('す')
            || after_de.starts_with('し')
            || after_de.starts_with('き')
            || after_de.starts_with('も')
            || after_de.starts_with('は')
        {
            search_from = de_pos + 'で'.len_utf8();
            continue;
        }
        // 向前找到最近的边界（哨兵 / 空白 / 标点）
        let before = &work[..de_pos];
        let seg_start = before
            .rfind(is_loc_stop_char)
            .map(|idx| idx + before[idx..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(0);
        let cand = &work[seg_start..de_pos];
        let char_cnt = cand.chars().count();
        let valid_len = (2..=16).contains(&char_cnt) || matches!(cand, "家" | "店");
        let not_excluded = !NON_LOC_JA.contains(&cand)
            && !cand.ends_with(['ま', 'の', 'け', 'い', 'っ', 'く', 'す', 'た', 'だ']);
        // 避免误拆「XでY」若前后都完全没有剩余标题（允许 `スターバックスで会議` 或 `会議 スターバックスで`）
        let has_other_title = !after_de.trim_matches(|c: char| is_loc_stop_char(c)).is_empty()
            || !work[..seg_start]
                .trim_matches(|c: char| is_loc_stop_char(c))
                .is_empty();
        if valid_len && not_excluded && has_other_title {
            return Some((seg_start, de_pos + 'で'.len_utf8(), cand.to_string()));
        }
        search_from = de_pos + 'で'.len_utf8();
    }
    None
}

fn find_zh_location_verb_split(chunk: &str) -> Option<usize> {
    const ACTION_VERBS: &[&str] = &[
        "共进午餐",
        "共进晚餐",
        "开周会",
        "开例会",
        "开会",
        "会议",
        "周会",
        "例会",
        "研讨会",
        "发布会",
        "分享会",
        "讨论",
        "评审",
        "复盘",
        "汇报",
        "演示",
        "培训",
        "讲座",
        "面谈",
        "面试",
        "见面",
        "碰头",
        "聊聊",
        "聊天",
        "办公",
        "工作",
        "加班",
        "写代码",
        "学习",
        "自习",
        "上课",
        "看书",
        "阅读",
        "聚餐",
        "吃午饭",
        "吃晚饭",
        "吃早餐",
        "吃火锅",
        "吃饭",
        "喝咖啡",
        "喝茶",
        "约会",
        "看电影",
        "健身",
        "锻炼",
        "跑步",
        "游泳",
        "打球",
        "瑜伽",
        "看病",
        "复诊",
        "体检",
        "洗牙",
        "理发",
        "购物",
        "逛街",
        "派对",
        "聚会",
        "活动",
        "签合同",
        "拜访",
        "接待",
        "值班",
        "提交",
        "买",
        "取",
        "与",
        "和",
        "跟",
    ];
    let mut best: Option<usize> = None;
    for verb in ACTION_VERBS {
        if let Some(pos) = chunk.find(verb)
            && pos > 0 && chunk[..pos].chars().count() >= 1 {
                best = Some(best.map_or(pos, |cur| cur.min(pos)));
            }
    }
    best
}

fn clean_title(s: &str) -> String {
    let mut cleaned = s.replace(TOKEN_SEP, " ");
    for filler in [
        "尽量", "最好", "できれば", "ideally", "大约", "左右", "提前", "，", ",", "。", "、",
    ] {
        cleaned = cleaned.replace(filler, " ");
    }
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, ':' | '：' | '-' | '–' | '—' | '·'))
        .trim()
        .to_string()
}

fn infer_color(title: &str, location: Option<&str>) -> CalendarColor {
    let low = format!("{} {}", title, location.unwrap_or("")).to_lowercase();
    if low.contains("跑")
        || low.contains("健身")
        || low.contains("瑜伽")
        || low.contains("游泳")
        || low.contains("运动")
        || low.contains("ジム")
        || low.contains("ヨガ")
        || low.contains("ランニング")
        || low.contains("gym")
        || low.contains("run")
    {
        CalendarColor::Mint
    } else if low.contains("聚餐")
        || low.contains("晚餐")
        || low.contains("午餐")
        || low.contains("派对")
        || low.contains("聚会")
        || low.contains("咖啡")
        || low.contains("星巴克")
        || low.contains("家庭")
        || low.contains("牙科")
        || low.contains("ランチ")
        || low.contains("ディナー")
        || low.contains("パーティー")
        || low.contains("スターバックス")
        || low.contains("カフェ")
        || low.contains("コーヒー")
        || low.contains("party")
        || low.contains("lunch")
        || low.contains("dinner")
        || low.contains("starbucks")
        || low.contains("coffee")
        || low.contains("cafe")
    {
        CalendarColor::Lavender
    } else if low.contains("学习")
        || low.contains("阅读")
        || low.contains("课")
        || low.contains("研讨")
        || low.contains("勉強")
        || low.contains("読書")
        || low.contains("ワークショップ")
        || low.contains("study")
        || low.contains("workshop")
        || low.contains("seminar")
    {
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
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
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
        assert!(!parsed.all_day);
        assert_eq!(parsed.target, NlTargetKind::Event);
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
    fn parses_all_natural_language_event_examples() {
        // 基准：2026-12-24（周四）09:30
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let now = 9 * 60 + 30;

        // 1. 周五中午12:30与凯特共进午餐
        let lunch = parse_nl_schedule_at("周五中午12:30与凯特共进午餐", thu, now, AppLang::Zh);
        assert_eq!(lunch.target, NlTargetKind::Event);
        assert_eq!(lunch.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(lunch.time, Some(TimeConstraint::Exact(12 * 60 + 30)));
        assert_eq!(lunch.duration_mins, 60);
        assert_eq!(lunch.title, "与凯特共进午餐");
        assert!(lunch.is_exact_single());

        // 2. 明天下午3点在星巴克开会 → 明天，下午3点到4点，在星巴克
        let sb = parse_nl_schedule_at("明天下午3点在星巴克开会", thu, now, AppLang::Zh);
        assert_eq!(sb.target, NlTargetKind::Event);
        assert_eq!(sb.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(sb.time, Some(TimeConstraint::Exact(15 * 60)));
        assert_eq!(sb.duration_mins, 60);
        assert_eq!(sb.location.as_deref(), Some("星巴克"));
        assert_eq!(sb.title, "开会");
        assert_eq!(sb.composed_notes(AppLang::Zh), "地点：星巴克");

        // 3. 下周三下午2点到4点团队会议 → 下周三，下午2点到4点
        let team = parse_nl_schedule_at("下周三下午2点到4点团队会议", thu, now, AppLang::Zh);
        assert_eq!(team.target, NlTargetKind::Event);
        assert_eq!(team.date, Some(NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()));
        assert_eq!(team.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(team.duration_mins, 120);
        assert_eq!(team.title, "团队会议");
        assert!(team.is_exact_single());

        // 4. 每周一上午10点周会 → 每周一，上午10点到11点
        let weekly = parse_nl_schedule_at("每周一上午10点周会", thu, now, AppLang::Zh);
        assert_eq!(weekly.target, NlTargetKind::Event);
        assert_eq!(weekly.recurrence, Recurrence::Weekly);
        assert_eq!(weekly.date, Some(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()));
        assert_eq!(weekly.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(weekly.duration_mins, 60);
        assert_eq!(weekly.title, "周会");
        assert!(weekly.is_exact_single());

        // 5. 30分钟后打电话 → 从现在起30分钟
        let call = parse_nl_schedule_at("30分钟后打电话", thu, now, AppLang::Zh);
        assert_eq!(call.target, NlTargetKind::Event);
        assert_eq!(call.date, Some(thu));
        assert_eq!(call.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(call.relative_offset_mins, Some(30));
        assert_eq!(call.title, "打电话");
        assert!(call.is_exact_single());

        // 跨午夜保护：23:45 + 30分钟后 → 次日 00:15
        let late_call = parse_nl_schedule_at("30分钟后打电话", thu, 23 * 60 + 45, AppLang::Zh);
        assert_eq!(late_call.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(late_call.time, Some(TimeConstraint::Exact(15)));

        // 6. 明天下午2点2小时研讨会 → 明天，下午2点到4点
        let sem = parse_nl_schedule_at("明天下午2点2小时研讨会", thu, now, AppLang::Zh);
        assert_eq!(sem.target, NlTargetKind::Event);
        assert_eq!(sem.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(sem.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(sem.duration_mins, 120);
        assert_eq!(sem.title, "研讨会");
        assert!(sem.is_exact_single());

        // 7. 12月25日派对 → 12月25日，全天
        let party = parse_nl_schedule_at("12月25日派对", thu, now, AppLang::Zh);
        assert_eq!(party.target, NlTargetKind::Event);
        assert_eq!(party.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert!(party.all_day);
        assert_eq!(party.time, None);
        assert_eq!(party.title, "派对");
        assert!(party.is_exact_single());
        let party_cands = solve_candidates(&party, &[thu], &[], thu, now, AppLang::Zh);
        assert_eq!(party_cands.len(), 1);
        assert_eq!(party_cands[0].date, NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
    }

    #[test]
    fn parses_natural_language_todos_with_all_fields() {
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let now = 9 * 60 + 30;

        // 1. 显式待办 + 截止日期 + 紧急优先级 + 备注
        let t1 = parse_nl_schedule_at(
            "待办 明天前提交报告 紧急 备注：同步更新版本号",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(t1.target, NlTargetKind::Todo);
        assert_eq!(t1.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(t1.priority, Some(2));
        assert_eq!(t1.title, "提交报告");
        assert_eq!(t1.notes, "同步更新版本号");
        assert_eq!(t1.time, None);
        assert!(!t1.all_day);

        // 2. 提醒我 + 日期 + 地点
        let t2 = parse_nl_schedule_at("提醒我周五在超市买牛奶", thu, now, AppLang::Zh);
        assert_eq!(t2.target, NlTargetKind::Todo);
        assert_eq!(t2.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(t2.location.as_deref(), Some("超市"));
        assert_eq!(t2.title, "买牛奶");

        // 3. 带具体时间的待办（创建并排期）
        let t3 = parse_nl_schedule_at("任务 明天下午3点代码评审 #工作", thu, now, AppLang::Zh);
        assert_eq!(t3.target, NlTargetKind::Todo);
        assert_eq!(t3.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(t3.time, Some(TimeConstraint::Exact(15 * 60)));
        assert_eq!(t3.color, CalendarColor::Amber);
        assert_eq!(t3.title, "代码评审");
        assert!(t3.is_exact_single());

        // 4. 无日期 + 重要优先级
        let t4 = parse_nl_schedule_at("待办 整理交付清单 无日期 重要", thu, now, AppLang::Zh);
        assert_eq!(t4.target, NlTargetKind::Todo);
        assert!(t4.no_date);
        assert_eq!(t4.date, None);
        assert_eq!(t4.priority, Some(1));
        assert_eq!(t4.title, "整理交付清单");

        // 5. 纯截止语气自动归为待办 + 「在线会议」不被误拆地点
        let t5 = parse_nl_schedule_at("周五前完成在线会议纪要", thu, now, AppLang::Zh);
        assert_eq!(t5.target, NlTargetKind::Todo);
        assert_eq!(t5.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(t5.location, None);
        assert_eq!(t5.title, "完成在线会议纪要");
    }

    #[test]
    fn parses_english_and_japanese_single_line_events_and_todos() {
        // 基准：2026-12-24（周四）09:30
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let now = 9 * 60 + 30;

        // 1. 英文经典单行全字段：Meeting at Starbucks tomorrow at 3pm for 2 hours
        let en1 = parse_nl_schedule_at(
            "Meeting at Starbucks tomorrow at 3pm for 2 hours",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(en1.target, NlTargetKind::Event);
        assert_eq!(en1.title, "Meeting");
        assert_eq!(en1.location.as_deref(), Some("Starbucks"));
        assert_eq!(en1.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(en1.time, Some(TimeConstraint::Exact(15 * 60)));
        assert_eq!(en1.duration_mins, 120);
        assert!(en1.is_exact_single());

        // 2. 英文：Lunch with Kate on Friday at 12:30pm
        let en2 = parse_nl_schedule_at(
            "Lunch with Kate on Friday at 12:30pm",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(en2.title, "Lunch with Kate");
        assert_eq!(en2.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(en2.time, Some(TimeConstraint::Exact(12 * 60 + 30)));
        assert_eq!(en2.duration_mins, 60);

        // 3. 英文：Team sync every Monday at 10am at Room B
        let en3 = parse_nl_schedule_at(
            "Team sync every Monday at 10am at Room B",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(en3.title, "Team sync");
        assert_eq!(en3.recurrence, Recurrence::Weekly);
        assert_eq!(en3.date, Some(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()));
        assert_eq!(en3.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(en3.location.as_deref(), Some("Room B"));

        // 4. 日语：明日午後3時にスターバックスで会議
        let ja1 = parse_nl_schedule_at("明日午後3時にスターバックスで会議", thu, now, AppLang::Ja);
        assert_eq!(ja1.target, NlTargetKind::Event);
        assert_eq!(ja1.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(ja1.time, Some(TimeConstraint::Exact(15 * 60)));
        assert_eq!(ja1.duration_mins, 60);
        assert_eq!(ja1.location.as_deref(), Some("スターバックス"));
        assert_eq!(ja1.title, "会議");
        assert_eq!(ja1.composed_notes(AppLang::Ja), "場所：スターバックス");

        // 5. 日语：来週水曜午後2時から4時まで会議室Aでチーム会議
        let ja2 = parse_nl_schedule_at(
            "来週水曜午後2時から4時まで会議室Aでチーム会議",
            thu,
            now,
            AppLang::Ja,
        );
        assert_eq!(ja2.date, Some(NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()));
        assert_eq!(ja2.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(ja2.duration_mins, 120);
        assert_eq!(ja2.location.as_deref(), Some("会議室A"));
        assert_eq!(ja2.title, "チーム会議");

        // 6. 日语：毎週月曜午前10時定例会議
        let ja3 = parse_nl_schedule_at("毎週月曜午前10時定例会議", thu, now, AppLang::Ja);
        assert_eq!(ja3.recurrence, Recurrence::Weekly);
        assert_eq!(ja3.date, Some(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()));
        assert_eq!(ja3.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(ja3.title, "定例会議");

        // 7. 日语：30分後に電話
        let ja4 = parse_nl_schedule_at("30分後に電話", thu, now, AppLang::Ja);
        assert_eq!(ja4.date, Some(thu));
        assert_eq!(ja4.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(ja4.relative_offset_mins, Some(30));
        assert_eq!(ja4.title, "電話");

        // 8. 日语：明日午後2時 2時間ワークショップ
        let ja5 = parse_nl_schedule_at("明日午後2時 2時間ワークショップ", thu, now, AppLang::Ja);
        assert_eq!(ja5.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(ja5.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(ja5.duration_mins, 120);
        assert_eq!(ja5.title, "ワークショップ");

        // 9. 日语：12月25日パーティー（全天）
        let ja6 = parse_nl_schedule_at("12月25日パーティー", thu, now, AppLang::Ja);
        assert_eq!(ja6.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert!(ja6.all_day);
        assert_eq!(ja6.title, "パーティー");

        // 10. 日语：金曜昼12:30ケイトとランチ
        let ja7 = parse_nl_schedule_at("金曜昼12:30ケイトとランチ", thu, now, AppLang::Ja);
        assert_eq!(ja7.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(ja7.time, Some(TimeConstraint::Exact(12 * 60 + 30)));
        assert_eq!(ja7.title, "ケイトとランチ");

        // 11. 日语待办：タスク 明日までにレポート提出 至急 メモ：最終版を確認
        let ja_todo = parse_nl_schedule_at(
            "タスク 明日までにレポート提出 至急 メモ：最終版を確認",
            thu,
            now,
            AppLang::Ja,
        );
        assert_eq!(ja_todo.target, NlTargetKind::Todo);
        assert_eq!(ja_todo.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(ja_todo.priority, Some(2));
        assert_eq!(ja_todo.title, "レポート提出");
        assert_eq!(ja_todo.notes, "最終版を確認");
        // 12. 深夜跨午夜区间：`今晚11点到次日1点 跨年倒数` / `23:00-01:00 深夜复盘` / `23時から翌1時まで 深夜作業`
        let ln1 = parse_nl_schedule_at("今晚11点到次日1点 跨年倒数", thu, now, AppLang::Zh);
        assert_eq!(ln1.date, Some(thu));
        assert_eq!(ln1.time, Some(TimeConstraint::Exact(23 * 60)));
        assert_eq!(ln1.duration_mins, 120);
        assert_eq!(ln1.title, "跨年倒数");

        let ln2 = parse_nl_schedule_at("23:00-01:00 深夜复盘", thu, now, AppLang::Zh);
        assert_eq!(ln2.time, Some(TimeConstraint::Exact(23 * 60)));
        assert_eq!(ln2.duration_mins, 120);
        assert_eq!(ln2.title, "深夜复盘");

        let ln3 = parse_nl_schedule_at("23時から翌1時まで 深夜作業", thu, now, AppLang::Ja);
        assert_eq!(ln3.time, Some(TimeConstraint::Exact(23 * 60)));
        assert_eq!(ln3.duration_mins, 120);
        assert_eq!(ln3.title, "深夜作業");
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

    #[test]
    fn parses_transit_and_prep_kinds_in_zh_ja_en() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();

        let p1 = parse_nl_schedule("明天下午3点在星巴克开会 骑车20分钟", today, AppLang::Zh);
        assert_eq!(p1.prep_mins, Some(20));
        assert_eq!(p1.prep_kind, PrepKind::Bike);
        assert_eq!(p1.location.as_deref(), Some("星巴克"));

        let p2 = parse_nl_schedule("周五上午10点客户拜访 开车1小时", today, AppLang::Zh);
        assert_eq!(p2.prep_mins, Some(60));
        assert_eq!(p2.prep_kind, PrepKind::Drive);

        let p3 = parse_nl_schedule("Meeting tomorrow at 2pm 30m walk", today, AppLang::Zh);
        assert_eq!(p3.prep_mins, Some(30));
        assert_eq!(p3.prep_kind, PrepKind::Walk);

        let p4 = parse_nl_schedule("明日14時に会議 電車で30分", today, AppLang::Ja);
        assert_eq!(p4.prep_mins, Some(30));
        assert_eq!(p4.prep_kind, PrepKind::Transit);

        // 边界用例：15分钟不被拆成5分钟、带前缀、英文 `to` 与大小写不敏感
        let p5 = parse_nl_schedule("周三上午10点汇报 提前15分钟准备", today, AppLang::Zh);
        assert_eq!(p5.prep_mins, Some(15));
        assert_eq!(p5.prep_kind, PrepKind::Prep);
        assert_eq!(p5.title, "汇报");

        let p6 = parse_nl_schedule("明天下午3点开车30分钟去机场", today, AppLang::Zh);
        assert_eq!(p6.prep_mins, Some(30));
        assert_eq!(p6.prep_kind, PrepKind::Drive);
        assert_eq!(p6.title, "去机场");

        let p7 = parse_nl_schedule("Client meeting tomorrow at 2pm 30M TO DRIVE", today, AppLang::Zh);
        assert_eq!(p7.prep_mins, Some(30));
        assert_eq!(p7.prep_kind, PrepKind::Drive);

        let p8 = parse_nl_schedule("周四上午评审 1小时 提前1.5小时通勤 30 min follow-up", today, AppLang::Zh);
        assert_eq!(p8.prep_mins, Some(90));
        assert_eq!(p8.prep_kind, PrepKind::Transit);
        assert_eq!(p8.followup_mins, Some(30));

        // 回归：日语 `1時間` 时长绝不能被误吞为 `1時`（01:00），且同数字时长在前时不误伤时间
        let p9 = parse_nl_schedule("火曜午前 レビュー 1時間 準備30分", today, AppLang::Ja);
        assert_eq!(p9.title, "レビュー");
        assert!(matches!(
            p9.time,
            Some(TimeConstraint::Window {
                kind: PeriodKind::Morning,
                ..
            })
        ));
        assert_eq!(p9.duration_mins, 60);
        assert_eq!(p9.prep_mins, Some(30));
        assert_eq!(p9.prep_kind, PrepKind::Prep);

        let p10 = parse_nl_schedule("明日 2時間 午後2時に会議", today, AppLang::Ja);
        assert_eq!(p10.title, "会議");
        assert_eq!(p10.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(p10.duration_mins, 120);

        let p11 = parse_nl_schedule("明日 10時から2時間 デザイン会議", today, AppLang::Ja);
        assert_eq!(p11.title, "デザイン会議");
        assert_eq!(p11.time, Some(TimeConstraint::Exact(10 * 60)));
        assert_eq!(p11.duration_mins, 120);

        let p12 = parse_nl_schedule("明日 2時間半 ワークショップ", today, AppLang::Ja);
        assert_eq!(p12.title, "ワークショップ");
        assert_eq!(p12.duration_mins, 150);
    }

    #[test]
    fn nlp_edge_cases_relative_dates_tonight_leap_day_early_morning_and_overflow_scan() {
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let now = 9 * 60;

        // 1. "the day after tomorrow" must match +2 days instead of "tomorrow"
        let dat = parse_nl_schedule_at(
            "Launch review the day after tomorrow at 2pm",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(dat.date, Some(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap()));
        assert_eq!(dat.time, Some(TimeConstraint::Exact(14 * 60)));
        assert_eq!(dat.title, "Launch review");

        // 2. "tonight" injects evening period: "Dinner tonight at 7" -> 19:00, "Dinner tonight" -> Evening window
        let tn_exact = parse_nl_schedule_at("Dinner tonight at 7", thu, now, AppLang::Zh);
        assert_eq!(tn_exact.date, Some(thu));
        assert_eq!(tn_exact.time, Some(TimeConstraint::Exact(19 * 60)));
        assert!(!tn_exact.all_day);
        assert_eq!(tn_exact.title, "Dinner");

        let tn_win = parse_nl_schedule_at("Dinner tonight", thu, now, AppLang::Zh);
        assert_eq!(tn_win.date, Some(thu));
        assert!(matches!(
            tn_win.time,
            Some(TimeConstraint::Window {
                kind: PeriodKind::Evening,
                ..
            })
        ));
        assert!(!tn_win.all_day);
        assert_eq!(tn_win.title, "Dinner");

        // 3. next_month_day on Jan 31 resolves "每月30日" forward to Mar 30
        let jan31 = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        let monthly30 = parse_nl_schedule_at("每月30日 交房租", jan31, now, AppLang::Zh);
        assert_eq!(monthly30.recurrence, Recurrence::Monthly);
        assert_eq!(
            monthly30.date,
            Some(NaiveDate::from_ymd_opt(2026, 3, 30).unwrap())
        );

        // 4. Leap day "2月29日" rolls forward to next leap year (2028-02-29)
        let leap = parse_nl_schedule_at("2月29日 闰年聚会", thu, now, AppLang::Zh);
        assert_eq!(leap.date, Some(NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()));
        assert_eq!(leap.title, "闰年聚会");

        // 5. find_month_day scans past earlier '月' and numeric overflow tokens
        let later_month = parse_nl_schedule_at("月报总结 12月25日 14:00", thu, now, AppLang::Zh);
        assert_eq!(
            later_month.date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap())
        );
        assert_eq!(later_month.time, Some(TimeConstraint::Exact(14 * 60)));

        let overflow_scan = parse_nl_schedule_at(
            "工单 999999999999999999/1 99999999:00 会议 12/25 14:30",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(
            overflow_scan.date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap())
        );
        assert_eq!(overflow_scan.time, Some(TimeConstraint::Exact(14 * 60 + 30)));

        // 6. EarlyMorning proposes 07:00 and find_prep_slot allows prep before 07:00 (down to 00:00)
        let fri = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let early = parse_nl_schedule_at("明天早上 晨跑 1小时 提前30分钟准备", thu, now, AppLang::Zh);
        let early_cands = solve_candidates(&early, &[thu, fri], &[], thu, now, AppLang::Zh);
        assert!(!early_cands.is_empty());
        assert_eq!(early_cands[0].date, fri);
        assert_eq!(early_cands[0].start_min, 7 * 60);
        assert_eq!(early_cands[0].prep_slot, Some((6 * 60 + 30, 7 * 60)));

        // 7. "at <hour>" does not false-match decimals, thousands separators, or dot-times
        let rate = parse_nl_schedule_at("Rate at 7.5% tomorrow", thu, now, AppLang::Zh);
        assert_eq!(rate.time, None);
        assert_eq!(rate.location, None);
        assert!(rate.title.contains("7.5%"));
        let budget = parse_nl_schedule_at("Budget at 10,000 tomorrow", thu, now, AppLang::Zh);
        assert_eq!(budget.time, None);
        assert_eq!(budget.location, None);
        assert!(budget.title.contains("at 10") && budget.title.contains("000"));

        // 7. day_busy_intervals uses clipped block bounds for overnight tail on next day
        let overnight_prev = mk_ev("late-prev", thu, 23 * 60, 26 * 60);
        let busy_fri = day_busy_intervals(&[overnight_prev], fri);
        assert_eq!(busy_fri, vec![(0, 2 * 60)]);
    }

    #[test]
    fn parses_advanced_recurrence_in_zh_ja_en() {
        let thu = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let now = 9 * 60;

        // 1. Yearly (Zh / Ja / En)
        let y_zh = parse_nl_schedule_at("每年10月1日 国庆假期", thu, now, AppLang::Zh);
        assert_eq!(y_zh.recurrence, Recurrence::Yearly);
        assert!(y_zh.recurrence_rule.is_none());
        assert_eq!(y_zh.date, Some(NaiveDate::from_ymd_opt(2027, 10, 1).unwrap()));
        assert_eq!(y_zh.title, "国庆假期");

        let y_ja = parse_nl_schedule_at("毎年3月15日 確定申告", thu, now, AppLang::Ja);
        assert_eq!(y_ja.recurrence, Recurrence::Yearly);
        assert_eq!(y_ja.title, "確定申告");

        let y_en = parse_nl_schedule_at("Passport check every year on Dec 25", thu, now, AppLang::Zh);
        assert_eq!(y_en.recurrence, Recurrence::Yearly);

        // 2. Interval > 1 (Zh / Ja / En)
        let i_zh1 = parse_nl_schedule_at("每两周下午2点 架构评审 共5次", thu, now, AppLang::Zh);
        assert_eq!(i_zh1.recurrence, Recurrence::Weekly);
        assert_eq!(
            i_zh1.recurrence_rule,
            Some(RecurrenceRule {
                interval: 2,
                end: RecurrenceEnd::Count(5),
                ..Default::default()
            })
        );
        assert_eq!(i_zh1.title, "架构评审");

        let i_zh2 = parse_nl_schedule_at("每两天 19:00 跑步 直到2027-01-31", thu, now, AppLang::Zh);
        assert_eq!(i_zh2.recurrence, Recurrence::Daily);
        assert_eq!(
            i_zh2.recurrence_rule,
            Some(RecurrenceRule {
                interval: 2,
                end: RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()),
                ..Default::default()
            })
        );

        let i_zh3 = parse_nl_schedule_at("每3个月 10:00 季度复盘", thu, now, AppLang::Zh);
        assert_eq!(i_zh3.recurrence, Recurrence::Monthly);
        assert_eq!(i_zh3.recurrence_rule.as_ref().unwrap().interval, 3);

        let i_ja = parse_nl_schedule_at("2週間ごと 14:00 定例 計6回", thu, now, AppLang::Ja);
        assert_eq!(i_ja.recurrence, Recurrence::Weekly);
        assert_eq!(
            i_ja.recurrence_rule,
            Some(RecurrenceRule {
                interval: 2,
                end: RecurrenceEnd::Count(6),
                ..Default::default()
            })
        );

        let i_en = parse_nl_schedule_at(
            "Sprint retro every 2 weeks at 10am for 4 times",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(i_en.recurrence, Recurrence::Weekly);
        assert_eq!(
            i_en.recurrence_rule,
            Some(RecurrenceRule {
                interval: 2,
                end: RecurrenceEnd::Count(4),
                ..Default::default()
            })
        );

        // 3. Multi-weekday (Zh / Ja / En)
        let mw_zh = parse_nl_schedule_at("每周二、四 10:00 英语课", thu, now, AppLang::Zh);
        assert_eq!(mw_zh.recurrence, Recurrence::Weekly);
        assert_eq!(
            mw_zh.recurrence_rule.as_ref().unwrap().by_weekdays,
            (1 << 1) | (1 << 3)
        );
        assert_eq!(mw_zh.title, "英语课");

        let mw_zh2 = parse_nl_schedule_at("每周一三五 07:00 晨跑", thu, now, AppLang::Zh);
        assert_eq!(
            mw_zh2.recurrence_rule.as_ref().unwrap().by_weekdays,
            (1 << 0) | (1 << 2) | (1 << 4)
        );

        let mw_ja = parse_nl_schedule_at("毎週火木 18:00 ジム", thu, now, AppLang::Ja);
        assert_eq!(mw_ja.recurrence, Recurrence::Weekly);
        assert_eq!(
            mw_ja.recurrence_rule.as_ref().unwrap().by_weekdays,
            (1 << 1) | (1 << 3)
        );

        let mw_en = parse_nl_schedule_at(
            "Standup every Mon, Wed, Fri at 9am until 2027-03-01",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(mw_en.recurrence, Recurrence::Weekly);
        assert_eq!(
            mw_en.recurrence_rule,
            Some(RecurrenceRule {
                by_weekdays: (1 << 0) | (1 << 2) | (1 << 4),
                end: RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap()),
                ..Default::default()
            })
        );

        // 4. Monthly NthWeekday (Zh / Ja / En)
        let nth_zh1 = parse_nl_schedule_at("每月最后一个周五 16:00 月度总结", thu, now, AppLang::Zh);
        assert_eq!(nth_zh1.recurrence, Recurrence::Monthly);
        assert_eq!(
            nth_zh1.recurrence_rule.as_ref().unwrap().monthly_mode,
            MonthlyRuleMode::NthWeekday {
                nth: -1,
                weekday: 4
            }
        );
        assert_eq!(nth_zh1.date, Some(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()));
        assert_eq!(nth_zh1.title, "月度总结");

        let nth_zh2 = parse_nl_schedule_at("每月第2个周二 14:00 账单对账", thu, now, AppLang::Zh);
        assert_eq!(
            nth_zh2.recurrence_rule.as_ref().unwrap().monthly_mode,
            MonthlyRuleMode::NthWeekday { nth: 2, weekday: 1 }
        );

        let nth_ja = parse_nl_schedule_at("毎月第2火曜 15:00 全体会議", thu, now, AppLang::Ja);
        assert_eq!(nth_ja.recurrence, Recurrence::Monthly);
        assert_eq!(
            nth_ja.recurrence_rule.as_ref().unwrap().monthly_mode,
            MonthlyRuleMode::NthWeekday { nth: 2, weekday: 1 }
        );

        let nth_en = parse_nl_schedule_at(
            "All hands last friday of every month at 4pm",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(nth_en.recurrence, Recurrence::Monthly);
        assert_eq!(
            nth_en.recurrence_rule.as_ref().unwrap().monthly_mode,
            MonthlyRuleMode::NthWeekday {
                nth: -1,
                weekday: 4
            }
        );

        // 5. Additional required variants & false-positive guards
        let biw = parse_nl_schedule_at("biweekly design sync at 10am", thu, now, AppLang::Zh);
        assert_eq!(biw.recurrence, Recurrence::Weekly);
        assert_eq!(biw.recurrence_rule.as_ref().unwrap().interval, 2);

        let eow = parse_nl_schedule_at("every other week 1:1 at 3pm", thu, now, AppLang::Zh);
        assert_eq!(eow.recurrence, Recurrence::Weekly);
        assert_eq!(eow.recurrence_rule.as_ref().unwrap().interval, 2);

        let e2d = parse_nl_schedule_at("Water plants every 2 days at 8am", thu, now, AppLang::Zh);
        assert_eq!(e2d.recurrence, Recurrence::Daily);
        assert_eq!(e2d.recurrence_rule.as_ref().unwrap().interval, 2);

        let e3m = parse_nl_schedule_at("Filter replace every 3 months at 9am", thu, now, AppLang::Zh);
        assert_eq!(e3m.recurrence, Recurrence::Monthly);
        assert_eq!(e3m.recurrence_rule.as_ref().unwrap().interval, 3);

        let tuth_en = parse_nl_schedule_at("Yoga every Tue and Thu at 7am", thu, now, AppLang::Zh);
        assert_eq!(tuth_en.recurrence, Recurrence::Weekly);
        assert_eq!(
            tuth_en.recurrence_rule.as_ref().unwrap().by_weekdays,
            (1 << 1) | (1 << 3)
        );

        let nth2_en = parse_nl_schedule_at(
            "Board sync 2nd tuesday of every month at 10am",
            thu,
            now,
            AppLang::Zh,
        );
        assert_eq!(nth2_en.recurrence, Recurrence::Monthly);
        assert_eq!(
            nth2_en.recurrence_rule.as_ref().unwrap().monthly_mode,
            MonthlyRuleMode::NthWeekday { nth: 2, weekday: 1 }
        );

        let g_zh = parse_nl_schedule_at("每隔2周 14:00 复盘 重复5次", thu, now, AppLang::Zh);
        assert_eq!(g_zh.recurrence, Recurrence::Weekly);
        assert_eq!(g_zh.recurrence_rule.as_ref().unwrap().interval, 2);
        assert_eq!(g_zh.recurrence_rule.as_ref().unwrap().end, RecurrenceEnd::Count(5));

        let y2_zh = parse_nl_schedule_at("每2年 10:00 体检", thu, now, AppLang::Zh);
        assert_eq!(y2_zh.recurrence, Recurrence::Yearly);
        assert_eq!(y2_zh.recurrence_rule.as_ref().unwrap().interval, 2);

        let ja_biw = parse_nl_schedule_at("隔週 10:00 ミーティング", thu, now, AppLang::Ja);
        assert_eq!(ja_biw.recurrence, Recurrence::Weekly);
        assert_eq!(ja_biw.recurrence_rule.as_ref().unwrap().interval, 2);

        // Guard: "每两周一次复盘" must NOT swallow "一" as Monday
        let once_guard = parse_nl_schedule_at("每两周一次复盘 15:00", thu, now, AppLang::Zh);
        assert_eq!(once_guard.recurrence, Recurrence::Weekly);
        assert_eq!(once_guard.recurrence_rule.as_ref().unwrap().interval, 2);
        assert_eq!(once_guard.title, "一次复盘");
    }
}
