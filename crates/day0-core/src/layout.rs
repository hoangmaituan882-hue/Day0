use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::model::{CalendarColor, CalendarEvent, MAX_DAY_END_MINS, MonthSortOrder};

/// 跨天全天通栏条目的布局几何。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllDaySpan {
    pub event_id: String,
    pub title: String,
    pub color: CalendarColor,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub solid_accent: bool,
    #[serde(default)]
    pub striped: bool,
    pub col_start: usize,
    pub col_span: usize,
    pub lane: usize,
    pub total_days: usize,
    pub continues_left: bool,
    pub continues_right: bool,
}

/// 单日时间网格中的放置块（支持真实日程卡，也支持折叠忙碌汇总块）。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum GridBlockKind {
    Event {
        event: CalendarEvent,
    },
    Cluster {
        count: usize,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlacedGridBlock {
    pub kind: GridBlockKind,
    pub start_min: u16,
    pub end_min: u16,
    pub sub_col: usize,
    pub sub_cols: usize,
}

/// 移动端/自适应缩放专用时间块：携带完整被聚合事件列表，便于点击灰卡一键展开或详情速览。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum AdaptiveBlockKind {
    Event {
        event: CalendarEvent,
    },
    Cluster {
        count: usize,
        events: Vec<CalendarEvent>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdaptiveGridBlock {
    pub kind: AdaptiveBlockKind,
    pub start_min: u16,
    pub end_min: u16,
    pub sub_col: usize,
    pub sub_cols: usize,
}

/// 将可见日期窗口 `days` 内的所有全天事件排布成紧凑不重叠的水平通道（lanes）。
pub fn layout_all_day(events: &[CalendarEvent], days: &[NaiveDate]) -> (Vec<AllDaySpan>, usize) {
    if days.is_empty() {
        return (Vec::new(), 0);
    }
    let first = days[0];
    let last = days[days.len() - 1];

    let mut raw: Vec<AllDaySpan> = Vec::new();
    for ev in events {
        if !ev.all_day {
            continue;
        }
        if ev.recurrence.is_recurring() {
            for (idx, &day) in days.iter().enumerate() {
                if ev.matches_occurrence(day) {
                    raw.push(AllDaySpan {
                        event_id: ev.id.clone(),
                        title: ev.title.clone(),
                        color: ev.color,
                        icon: ev.icon.clone(),
                        solid_accent: ev.solid_accent,
                        striped: ev.striped,
                        col_start: idx,
                        col_span: 1,
                        lane: 0,
                        total_days: 1,
                        continues_left: false,
                        continues_right: false,
                    });
                }
            }
            continue;
        }

        let ev_end = ev.end_date.max(ev.start_date);
        if ev_end < first || ev.start_date > last {
            continue;
        }
        let clipped_start = ev.start_date.max(first);
        let clipped_end = ev_end.min(last);
        let col_start = (clipped_start - first).num_days().max(0) as usize;
        let col_end = (clipped_end - first).num_days().max(0) as usize;
        let total_days = ((ev_end - ev.start_date).num_days() + 1).max(1) as usize;
        raw.push(AllDaySpan {
            event_id: ev.id.clone(),
            title: ev.title.clone(),
            color: ev.color,
            icon: ev.icon.clone(),
            solid_accent: ev.solid_accent,
            striped: ev.striped,
            col_start,
            col_span: col_end.saturating_sub(col_start) + 1,
            lane: 0,
            total_days,
            continues_left: ev.start_date < first,
            continues_right: ev_end > last,
        });
    }

    // 跨天更长、开始更早的排在上面，视觉更稳
    raw.sort_by(|a, b| {
        a.col_start
            .cmp(&b.col_start)
            .then_with(|| b.col_span.cmp(&a.col_span))
            .then_with(|| a.title.cmp(&b.title))
    });

    let mut lane_ends: Vec<usize> = Vec::new();
    for item in &mut raw {
        let mut chosen = None;
        for (lane_idx, end_exclusive) in lane_ends.iter_mut().enumerate() {
            if *end_exclusive <= item.col_start {
                *end_exclusive = item.col_start + item.col_span;
                chosen = Some(lane_idx);
                break;
            }
        }
        if let Some(lane_idx) = chosen {
            item.lane = lane_idx;
        } else {
            item.lane = lane_ends.len();
            lane_ends.push(item.col_start + item.col_span);
        }
    }

    (raw, lane_ends.len())
}

/// 计算单日 `day` 的所有定时日程块（标准 24 小时视图，向后兼容）。
pub fn layout_day_timed(
    events: &[CalendarEvent],
    day: NaiveDate,
    focus_mask: bool,
) -> Vec<PlacedGridBlock> {
    layout_day_timed_ext(events, day, focus_mask, DAY_MINUTES)
}

/// 计算单日 `day` 的所有定时日程块（支持 `day_end_mins` 深夜延展至 `25:00..28:00`）：
/// - 若跨午夜事件结束时间 `<= day_end_mins`，完整显示在开始日同一天，不拆到次日；
/// - 若超过 `day_end_mins`（例如关闭延展 `24:00` 或通宵活动），按午夜切分到当日与次日 0:00 起。
pub fn layout_day_timed_ext(
    events: &[CalendarEvent],
    day: NaiveDate,
    focus_mask: bool,
    day_end_mins: u16,
) -> Vec<PlacedGridBlock> {
    let limit = day_end_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
    let prev_day = day - Duration::days(1);

    let mut day_events: Vec<(CalendarEvent, u16, u16)> = Vec::new();
    for ev in events {
        if ev.all_day {
            continue;
        }
        let eff_end = ev.effective_end_min();
        let starts_today = if ev.recurrence.is_recurring() {
            ev.matches_occurrence(day)
        } else {
            day == ev.start_date
        };
        if starts_today {
            let disp_end = if eff_end <= limit {
                eff_end.min(limit)
            } else {
                DAY_MINUTES.max(ev.start_min)
            };
            day_events.push((ev.clone(), ev.start_min, disp_end));
        }
        // 前一日跨午夜且超出单日结束上限的事件：在当日 0:00 起渲染剩余尾段
        let starts_prev = if ev.recurrence.is_recurring() {
            ev.matches_occurrence(prev_day)
        } else {
            prev_day == ev.start_date
        };
        if eff_end > limit && starts_prev {
            let tail_end = eff_end.saturating_sub(DAY_MINUTES).clamp(15, DAY_MINUTES);
            day_events.push((ev.clone(), 0, tail_end));
        }
    }

    finalize_day_blocks(day_events, focus_mask)
}

/// 单遍 O(N) 批量计算多日 `days` 的全部定时日程块：
/// - 当 `days` 连续时，非重复事件直接 O(1) 映射到目标日（含跨午夜次日尾段），仅重复事件按日匹配；
/// - 与逐日调用 `layout_day_timed_ext` 保持 100% 字节级一致的输出。
pub fn layout_days_timed_batch(
    events: &[CalendarEvent],
    days: &[NaiveDate],
    focus_mask: bool,
    day_end_mins: u16,
) -> Vec<Vec<PlacedGridBlock>> {
    if days.is_empty() {
        return Vec::new();
    }
    let limit = day_end_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
    let first_day = days[0];
    let last_day = days[days.len() - 1];
    let is_contiguous = days
        .iter()
        .enumerate()
        .all(|(i, &d)| d == first_day + Duration::days(i as i64));

    let mut per_day: Vec<Vec<(CalendarEvent, u16, u16)>> = vec![Vec::new(); days.len()];
    let day_len_i64 = days.len() as i64;

    for ev in events {
        if ev.all_day {
            continue;
        }
        let eff_end = ev.effective_end_min();
        let disp_end = if eff_end <= limit {
            eff_end.min(limit)
        } else {
            DAY_MINUTES.max(ev.start_min)
        };
        let has_tail = eff_end > limit;
        let tail_end = if has_tail {
            eff_end.saturating_sub(DAY_MINUTES).clamp(15, DAY_MINUTES)
        } else {
            0
        };

        if !ev.recurrence.is_recurring() && is_contiguous {
            let offset = (ev.start_date - first_day).num_days();
            if offset >= 0 && offset < day_len_i64 {
                per_day[offset as usize].push((ev.clone(), ev.start_min, disp_end));
            }
            if has_tail {
                let tail_offset = offset + 1;
                if tail_offset >= 0 && tail_offset < day_len_i64 {
                    per_day[tail_offset as usize].push((ev.clone(), 0, tail_end));
                }
            }
        } else {
            if is_contiguous && ev.start_date > last_day {
                continue;
            }
            for (idx, &day) in days.iter().enumerate() {
                let starts_today = if ev.recurrence.is_recurring() {
                    ev.matches_occurrence(day)
                } else {
                    day == ev.start_date
                };
                if starts_today {
                    per_day[idx].push((ev.clone(), ev.start_min, disp_end));
                }
                if has_tail {
                    let prev_day = day - Duration::days(1);
                    let starts_prev = if ev.recurrence.is_recurring() {
                        ev.matches_occurrence(prev_day)
                    } else {
                        prev_day == ev.start_date
                    };
                    if starts_prev {
                        per_day[idx].push((ev.clone(), 0, tail_end));
                    }
                }
            }
        }
    }

    per_day
        .into_iter()
        .map(|day_events| finalize_day_blocks(day_events, focus_mask))
        .collect()
}

#[inline]
fn clamp_block_end(start_min: u16, end_min: u16) -> u16 {
    if end_min <= DAY_MINUTES {
        end_min.max(
            start_min
                .saturating_add(MIN_EVENT_DURATION_MINS)
                .min(DAY_MINUTES),
        )
    } else {
        end_min.max(start_min.saturating_add(MIN_EVENT_DURATION_MINS))
    }
}

fn finalize_day_blocks(
    mut day_events: Vec<(CalendarEvent, u16, u16)>,
    focus_mask: bool,
) -> Vec<PlacedGridBlock> {
    day_events.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.title.cmp(&b.0.title))
    });

    // 当开启「聚焦/折叠次要事件」时，将连续或重叠的 secondary 事件聚合成灰色忙碌汇总块
    let mut blocks: Vec<PlacedGridBlock> = Vec::new();
    if focus_mask {
        let mut secondary_bucket: Vec<(CalendarEvent, u16, u16)> = Vec::new();
        for (ev, s, e) in day_events {
            if ev.secondary {
                secondary_bucket.push((ev, s, e));
            } else {
                blocks.push(PlacedGridBlock {
                    start_min: s,
                    end_min: clamp_block_end(s, e),
                    kind: GridBlockKind::Event { event: ev },
                    sub_col: 0,
                    sub_cols: 1,
                });
            }
        }
        // 按视觉起点（纳入准备/行程时间）排序，再合并间隔 <= 30 分钟的次要事件为灰色折叠块
        secondary_bucket.sort_by(|a, b| {
            let va = if a.1 == a.0.start_min {
                a.1.saturating_sub(a.0.effective_prep_mins())
            } else {
                a.1
            };
            let vb = if b.1 == b.0.start_min {
                b.1.saturating_sub(b.0.effective_prep_mins())
            } else {
                b.1
            };
            va.cmp(&vb).then_with(|| b.2.cmp(&a.2))
        });
        let mut group: Vec<(CalendarEvent, u16, u16)> = Vec::new();
        let mut group_end = 0u16;
        let flush_group =
            |grp: &mut Vec<(CalendarEvent, u16, u16)>, out: &mut Vec<PlacedGridBlock>| {
                if grp.is_empty() {
                    return;
                }
                if grp.len() == 1 {
                    let (ev, s, e) = grp.remove(0);
                    out.push(PlacedGridBlock {
                        start_min: s,
                        end_min: clamp_block_end(s, e),
                        kind: GridBlockKind::Event { event: ev },
                        sub_col: 0,
                        sub_cols: 1,
                    });
                } else {
                    let start_min = grp.iter().map(|(_, s, _)| *s).min().unwrap_or(0);
                    let end_min = grp
                        .iter()
                        .map(|(_, s, e)| clamp_block_end(*s, *e))
                        .max()
                        .unwrap_or(start_min + 30);
                    let count = grp.len();
                    grp.clear();
                    out.push(PlacedGridBlock {
                        start_min,
                        end_min,
                        kind: GridBlockKind::Cluster { count },
                        sub_col: 0,
                        sub_cols: 1,
                    });
                }
            };

        for (ev, s, e) in secondary_bucket {
            let v_start = if s == ev.start_min {
                s.saturating_sub(ev.effective_prep_mins())
            } else {
                s
            };
            if group.is_empty() {
                group_end = clamp_block_end(s, e);
                group.push((ev, s, e));
            } else if v_start <= group_end.saturating_add(30) {
                group_end = group_end.max(clamp_block_end(s, e));
                group.push((ev, s, e));
            } else {
                flush_group(&mut group, &mut blocks);
                group_end = clamp_block_end(s, e);
                group.push((ev, s, e));
            }
        }
        flush_group(&mut group, &mut blocks);
        blocks.sort_by(|a, b| a.start_min.cmp(&b.start_min).then_with(|| b.end_min.cmp(&a.end_min)));
    } else {
        for (ev, s, e) in day_events {
            blocks.push(PlacedGridBlock {
                start_min: s,
                end_min: clamp_block_end(s, e),
                kind: GridBlockKind::Event { event: ev },
                sub_col: 0,
                sub_cols: 1,
            });
        }
    }

    assign_overlap_columns(&mut blocks);
    blocks
}

/// 复刻 Calico 双向双指捏合（纵向压缩小时高度 / 横向捏成 4–7 天窄列）的实时语义 LOD 合并算法：
/// - 纵向压紧（`hour_height <= 31px`）：把紧邻或间隔 <= 15m 的多场日程实时聚合成中性灰汇总卡（`2 项 · 3h`）；
/// - 横向变窄（`col_width < 88px`）：把重叠导致子列过窄（`< 44px`）或高密度簇聚合成清晰灰卡，彻底避免 7 天视图挤成细条；
/// - 两指张开即无损拆回独立彩色日程卡。
pub fn layout_day_timed_adaptive(
    events: &[CalendarEvent],
    day: NaiveDate,
    focus_mask: bool,
    hour_height: f32,
    col_width: f32,
) -> Vec<AdaptiveGridBlock> {
    layout_days_timed_adaptive_batch(events, &[day], focus_mask, hour_height, col_width, 24 * 60)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// 批量计算多天自适应 LOD 排布（单遍 O(N) 扫描 + 支持 `day_end_mins` 24–28h 深夜同日延伸与次日尾段拆分 + 纳入准备时间防重叠）。
pub fn layout_days_timed_adaptive_batch(
    events: &[CalendarEvent],
    days: &[NaiveDate],
    focus_mask: bool,
    hour_height: f32,
    col_width: f32,
    day_end_mins: u16,
) -> Vec<Vec<AdaptiveGridBlock>> {
    if days.is_empty() {
        return Vec::new();
    }
    let limit = day_end_mins.clamp(24 * 60, MAX_DAY_END_MINS);
    let mut per_day: Vec<Vec<(CalendarEvent, u16, u16)>> =
        (0..days.len()).map(|_| Vec::new()).collect();

    let first_day = days[0];
    let last_day = days[days.len() - 1];
    let is_contiguous = days.windows(2).all(|w| w[1] == w[0] + Duration::days(1));

    for ev in events {
        if ev.all_day {
            continue;
        }
        let eff_end = ev.effective_end_min();
        let disp_end = if eff_end <= limit {
            eff_end.min(limit)
        } else {
            DAY_MINUTES.max(ev.start_min)
        };
        let has_tail = eff_end > limit;
        let tail_end = if has_tail {
            eff_end.saturating_sub(24 * 60).clamp(15, 24 * 60)
        } else {
            0
        };

        if !ev.recurrence.is_recurring() && is_contiguous {
            let offset = (ev.start_date - first_day).num_days();
            if offset >= 0 && (offset as usize) < days.len() {
                per_day[offset as usize].push((ev.clone(), ev.start_min, disp_end));
            }
            if has_tail {
                let tail_offset = offset + 1;
                if tail_offset >= 0 && (tail_offset as usize) < days.len() {
                    per_day[tail_offset as usize].push((ev.clone(), 0, tail_end));
                }
            }
        } else {
            if is_contiguous && ev.start_date > last_day {
                continue;
            }
            for (idx, &day) in days.iter().enumerate() {
                let starts_today = if ev.recurrence.is_recurring() {
                    ev.matches_occurrence(day)
                } else {
                    day == ev.start_date
                };
                if starts_today {
                    per_day[idx].push((ev.clone(), ev.start_min, disp_end));
                }
                if has_tail {
                    let prev_day = day - Duration::days(1);
                    let starts_prev = if ev.recurrence.is_recurring() {
                        ev.matches_occurrence(prev_day)
                    } else {
                        prev_day == ev.start_date
                    };
                    if starts_prev {
                        per_day[idx].push((ev.clone(), 0, tail_end));
                    }
                }
            }
        }
    }

    per_day
        .into_iter()
        .map(|day_events| finalize_day_adaptive_blocks(day_events, focus_mask, hour_height, col_width))
        .collect()
}

fn adaptive_visual_start(blk: &AdaptiveGridBlock) -> u16 {
    match &blk.kind {
        AdaptiveBlockKind::Event { event } if blk.start_min == event.start_min => {
            blk.start_min.saturating_sub(event.effective_prep_mins())
        }
        _ => blk.start_min,
    }
}

fn finalize_day_adaptive_blocks(
    mut day_events: Vec<(CalendarEvent, u16, u16)>,
    focus_mask: bool,
    hour_height: f32,
    col_width: f32,
) -> Vec<AdaptiveGridBlock> {
    day_events.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.title.cmp(&b.0.title))
    });

    // 1. 先处理 focus_mask 折叠次要事件，同时保留完整事件列表
    let mut blocks: Vec<AdaptiveGridBlock> = Vec::new();
    if focus_mask {
        let mut sec_bucket: Vec<(CalendarEvent, u16, u16)> = Vec::new();
        for (ev, s, e) in day_events {
            if ev.secondary {
                sec_bucket.push((ev, s, e));
            } else {
                blocks.push(AdaptiveGridBlock {
                    start_min: s,
                    end_min: clamp_block_end(s, e),
                    kind: AdaptiveBlockKind::Event { event: ev },
                    sub_col: 0,
                    sub_cols: 1,
                });
            }
        }
        push_grouped_events_spans(sec_bucket, 30, &mut blocks);
    } else {
        for (ev, s, e) in day_events {
            blocks.push(AdaptiveGridBlock {
                start_min: s,
                end_min: clamp_block_end(s, e),
                kind: AdaptiveBlockKind::Event { event: ev },
                sub_col: 0,
                sub_cols: 1,
            });
        }
    }
    blocks.sort_by(|a, b| {
        adaptive_visual_start(a)
            .cmp(&adaptive_visual_start(b))
            .then_with(|| b.end_min.cmp(&a.end_min))
    });

    // 2. 纵向压紧（如一屏塞进 24 小时）：把紧密相连且视觉高度不足以舒适双行显示的事件聚合成灰卡
    let tight_vertical = hour_height <= 31.0;
    let narrow_col = col_width < 88.0;

    if tight_vertical {
        let mut merged: Vec<AdaptiveGridBlock> = Vec::new();
        let mut run_events: Vec<CalendarEvent> = Vec::new();
        let mut run_start = 0u16;
        let mut run_end = 0u16;

        let flush_run = |evts: &mut Vec<CalendarEvent>,
                         rs: u16,
                         re: u16,
                         out: &mut Vec<AdaptiveGridBlock>| {
            if evts.is_empty() {
                return;
            }
            if evts.len() == 1 {
                let ev = evts.remove(0);
                out.push(AdaptiveGridBlock {
                    start_min: rs,
                    end_min: clamp_block_end(rs, re),
                    kind: AdaptiveBlockKind::Event { event: ev },
                    sub_col: 0,
                    sub_cols: 1,
                });
            } else {
                let list = std::mem::take(evts);
                let count = list.len();
                out.push(AdaptiveGridBlock {
                    start_min: rs,
                    end_min: re,
                    kind: AdaptiveBlockKind::Cluster {
                        count,
                        events: list,
                    },
                    sub_col: 0,
                    sub_cols: 1,
                });
            }
        };

        for blk in blocks {
            let blk_vstart = adaptive_visual_start(&blk);
            let blk_evts = match blk.kind {
                AdaptiveBlockKind::Event { event } => vec![event],
                AdaptiveBlockKind::Cluster { events, .. } => events,
            };
            if run_events.is_empty() {
                run_start = blk.start_min;
                run_end = blk.end_min;
                run_events = blk_evts;
            } else if blk_vstart <= run_end.saturating_add(15) {
                run_start = run_start.min(blk.start_min);
                run_end = run_end.max(blk.end_min);
                run_events.extend(blk_evts);
            } else {
                flush_run(&mut run_events, run_start, run_end, &mut merged);
                run_start = blk.start_min;
                run_end = blk.end_min;
                run_events = blk_evts;
            }
        }
        flush_run(&mut run_events, run_start, run_end, &mut merged);
        blocks = merged;
    }

    // 3. 连通重叠簇分列（纳入准备时间视觉起点防重叠）；列宽过窄时自动合并成清晰灰卡
    let mut final_blocks: Vec<AdaptiveGridBlock> = Vec::new();
    let n = blocks.len();
    let mut i = 0;
    while i < n {
        let mut cluster_end = i + 1;
        let mut max_end = blocks[i].end_min;
        while cluster_end < n && adaptive_visual_start(&blocks[cluster_end]) < max_end {
            max_end = max_end.max(blocks[cluster_end].end_min);
            cluster_end += 1;
        }

        let mut col_ends: Vec<u16> = Vec::new();
        for blk in &mut blocks[i..cluster_end] {
            let v_start = adaptive_visual_start(blk);
            let mut placed = None;
            for (c_idx, c_end) in col_ends.iter_mut().enumerate() {
                if *c_end <= v_start {
                    *c_end = blk.end_min;
                    placed = Some(c_idx);
                    break;
                }
            }
            if let Some(c_idx) = placed {
                blk.sub_col = c_idx;
            } else {
                blk.sub_col = col_ends.len();
                col_ends.push(blk.end_min);
            }
        }
        let total_cols = col_ends.len().max(1);
        let sub_col_w = col_width / total_cols as f32;

        let should_collapse = narrow_col
            && (cluster_end - i) >= 2
            && (sub_col_w < 44.0 || (col_width < 66.0 && total_cols >= 2));

        if should_collapse {
            let mut collected: Vec<CalendarEvent> = Vec::new();
            let mut s_min = u16::MAX;
            let mut e_min = 0u16;
            for blk in &blocks[i..cluster_end] {
                s_min = s_min.min(blk.start_min);
                e_min = e_min.max(blk.end_min);
                match &blk.kind {
                    AdaptiveBlockKind::Event { event } => collected.push(event.clone()),
                    AdaptiveBlockKind::Cluster { events, .. } => collected.extend(events.clone()),
                }
            }
            let count = collected.len();
            final_blocks.push(AdaptiveGridBlock {
                kind: AdaptiveBlockKind::Cluster {
                    count,
                    events: collected,
                },
                start_min: s_min,
                end_min: e_min,
                sub_col: 0,
                sub_cols: 1,
            });
        } else {
            for blk in &mut blocks[i..cluster_end] {
                blk.sub_cols = total_cols;
                final_blocks.push(blk.clone());
            }
        }

        i = cluster_end;
    }

    final_blocks
}

fn push_grouped_events_spans(
    mut bucket: Vec<(CalendarEvent, u16, u16)>,
    max_gap_mins: u16,
    out: &mut Vec<AdaptiveGridBlock>,
) {
    bucket.sort_by(|a, b| {
        let va = if a.1 == a.0.start_min {
            a.1.saturating_sub(a.0.effective_prep_mins())
        } else {
            a.1
        };
        let vb = if b.1 == b.0.start_min {
            b.1.saturating_sub(b.0.effective_prep_mins())
        } else {
            b.1
        };
        va.cmp(&vb).then_with(|| b.2.cmp(&a.2))
    });
    let mut group: Vec<(CalendarEvent, u16, u16)> = Vec::new();
    let mut group_end = 0u16;
    let flush = |grp: &mut Vec<(CalendarEvent, u16, u16)>, dst: &mut Vec<AdaptiveGridBlock>| {
        if grp.is_empty() {
            return;
        }
        if grp.len() == 1 {
            let (ev, s, e) = grp.remove(0);
            dst.push(AdaptiveGridBlock {
                start_min: s,
                end_min: clamp_block_end(s, e),
                kind: AdaptiveBlockKind::Event { event: ev },
                sub_col: 0,
                sub_cols: 1,
            });
        } else {
            let start_min = grp.iter().map(|(_, s, _)| *s).min().unwrap_or(0);
            let end_min = grp
                .iter()
                .map(|(_, s, e)| clamp_block_end(*s, *e))
                .max()
                .unwrap_or(start_min + 30);
            let list: Vec<CalendarEvent> = grp.drain(..).map(|(ev, _, _)| ev).collect();
            let count = list.len();
            dst.push(AdaptiveGridBlock {
                start_min,
                end_min,
                kind: AdaptiveBlockKind::Cluster {
                    count,
                    events: list,
                },
                sub_col: 0,
                sub_cols: 1,
            });
        }
    };
    for (ev, s, e) in bucket {
        let v_start = if s == ev.start_min {
            s.saturating_sub(ev.effective_prep_mins())
        } else {
            s
        };
        if group.is_empty() {
            group_end = clamp_block_end(s, e);
            group.push((ev, s, e));
        } else if v_start <= group_end.saturating_add(max_gap_mins) {
            group_end = group_end.max(clamp_block_end(s, e));
            group.push((ev, s, e));
        } else {
            flush(&mut group, out);
            group_end = clamp_block_end(s, e);
            group.push((ev, s, e));
        }
    }
    flush(&mut group, out);
}

/// 计算时间块用于重叠分列的视觉起点（包含附着于卡片上方的行程/准备时间，避免与前置日程遮挡）。
#[inline]
fn block_visual_start(blk: &PlacedGridBlock) -> u16 {
    match &blk.kind {
        GridBlockKind::Event { event } if blk.start_min == event.start_min => {
            blk.start_min.saturating_sub(event.effective_prep_mins())
        }
        _ => blk.start_min,
    }
}

/// 标准区间图连通分量分列算法：把重叠日程优雅拆成 2~N 个等宽子列（不遮挡、不浪费宽度）。
fn assign_overlap_columns(blocks: &mut [PlacedGridBlock]) {
    blocks.sort_by(|a, b| {
        block_visual_start(a)
            .cmp(&block_visual_start(b))
            .then_with(|| b.end_min.cmp(&a.end_min))
    });
    let n = blocks.len();
    let mut i = 0;
    while i < n {
        // 找到从 i 开始的连通重叠簇 [i..cluster_end)
        let mut cluster_end = i + 1;
        let mut max_end = blocks[i].end_min;
        while cluster_end < n && block_visual_start(&blocks[cluster_end]) < max_end {
            max_end = max_end.max(blocks[cluster_end].end_min);
            cluster_end += 1;
        }

        // 在簇内贪心分配最左空闲子列
        let mut col_ends: Vec<u16> = Vec::new();
        for blk in &mut blocks[i..cluster_end] {
            let v_start = block_visual_start(blk);
            let mut placed = None;
            for (c_idx, c_end) in col_ends.iter_mut().enumerate() {
                if *c_end <= v_start {
                    *c_end = blk.end_min;
                    placed = Some(c_idx);
                    break;
                }
            }
            if let Some(c_idx) = placed {
                blk.sub_col = c_idx;
            } else {
                blk.sub_col = col_ends.len();
                col_ends.push(blk.end_min);
            }
        }
        let total_cols = col_ends.len().max(1);
        for blk in &mut blocks[i..cluster_end] {
            blk.sub_cols = total_cols;
        }

        i = cluster_end;
    }
}

// ───────────────────────── 直接拖拽与磁吸纯数学引擎 ─────────────────────────

pub const SNAP_DEFAULT_MINS: u16 = 15;
pub const SNAP_FINE_MINS: u16 = 5;
pub const MIN_EVENT_DURATION_MINS: u16 = 15;
pub const DAY_MINUTES: u16 = 24 * 60;

/// 按 `step`（默认 15 分钟，按住 Alt 为 5 分钟）四舍五入磁吸并钳制在 `[0, max_mins]`。
pub fn snap_minutes_max(raw_mins: f32, step: u16, max_mins: u16) -> u16 {
    let s = step.max(1) as f32;
    let hi = max_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS) as f32;
    let snapped = (raw_mins / s).round() * s;
    snapped.clamp(0.0, hi) as u16
}

/// 按 `step`（默认 15 分钟，按住 Alt 为 5 分钟）四舍五入磁吸并钳制在 `[0, 1440]`。
pub fn snap_minutes(raw_mins: f32, step: u16) -> u16 {
    snap_minutes_max(raw_mins, step, DAY_MINUTES)
}

/// 将网格内容区局部 Y 像素转换为磁吸后的分钟数（支持深夜延展上限 `max_mins`）。
pub fn y_to_minutes_max(local_y: f32, hour_height: f32, step: u16, max_mins: u16) -> u16 {
    if hour_height <= 0.0 {
        return 0;
    }
    let raw = (local_y / hour_height) * 60.0;
    snap_minutes_max(raw, step, max_mins)
}

/// 将网格内容区局部 Y 像素转换为磁吸后的分钟数。
pub fn y_to_minutes(local_y: f32, hour_height: f32, step: u16) -> u16 {
    y_to_minutes_max(local_y, hour_height, step, DAY_MINUTES)
}

/// 将网格内容区局部 Y 像素转换为未磁吸的精确分钟数（支持深夜延展上限 `max_mins`）。
pub fn y_to_exact_minutes_max(local_y: f32, hour_height: f32, max_mins: u16) -> f32 {
    if hour_height <= 0.0 {
        return 0.0;
    }
    let hi = max_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS) as f32;
    ((local_y / hour_height) * 60.0).clamp(0.0, hi)
}

/// 将网格内容区局部 Y 像素转换为未磁吸的精确分钟数（用于计算抓取相对偏移）。
pub fn y_to_exact_minutes(local_y: f32, hour_height: f32) -> f32 {
    y_to_exact_minutes_max(local_y, hour_height, DAY_MINUTES)
}

/// 将多日容器局部 X 像素映射到可见列索引 `0..day_count`。
pub fn x_to_day_index(local_x: f32, total_width: f32, day_count: usize) -> usize {
    if day_count <= 1 || total_width <= 0.0 {
        return 0;
    }
    let ratio = (local_x / total_width).clamp(0.0, 0.99999);
    ((ratio * day_count as f32).floor() as usize).min(day_count - 1)
}

/// 移动卡片时保持原始时长不变，在 `0:00` 与 `max_mins`（如次日 `+1:00`）边界优雅钳制，且开始时刻不晚于 `23:45`。
pub fn clamp_move_range_max(
    desired_start_min: i32,
    duration: u16,
    step: u16,
    max_mins: u16,
) -> (u16, u16) {
    let hi = max_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
    let dur = duration.clamp(MIN_EVENT_DURATION_MINS, hi);
    let max_start = hi
        .saturating_sub(dur)
        .min(DAY_MINUTES.saturating_sub(MIN_EVENT_DURATION_MINS));
    let snapped = snap_minutes_max(desired_start_min as f32, step, hi).min(max_start);
    (snapped, (snapped + dur).min(hi))
}

/// 移动卡片时保持原始时长不变，在 0:00 与 24:00 边界优雅钳制。
pub fn clamp_move_range(desired_start_min: i32, duration: u16, step: u16) -> (u16, u16) {
    clamp_move_range_max(desired_start_min, duration, step, DAY_MINUTES)
}

/// 拖拽底边调整结束时间（保持最小时长 15m，不超过 `max_mins`）。
pub fn compute_resize_bottom_max(orig_start: u16, target_end_raw: u16, max_mins: u16) -> u16 {
    let hi = max_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
    let min_end = orig_start.saturating_add(MIN_EVENT_DURATION_MINS).min(hi);
    target_end_raw.clamp(min_end, hi)
}

/// 拖拽底边调整结束时间（保持最小时长 15m，不超过 24:00）。
pub fn compute_resize_bottom(orig_start: u16, target_end_raw: u16) -> u16 {
    compute_resize_bottom_max(orig_start, target_end_raw, DAY_MINUTES)
}

/// 拖拽顶边调整开始时间（保持最小时长 15m，不低于 0:00）。
pub fn compute_resize_top(orig_end: u16, target_start_raw: u16) -> u16 {
    let max_start = orig_end
        .saturating_sub(MIN_EVENT_DURATION_MINS)
        .min(DAY_MINUTES.saturating_sub(MIN_EVENT_DURATION_MINS));
    target_start_raw.min(max_start)
}

/// 空白时段按住拖拉创建（支持向下拉入次日深夜区间 `max_mins`）。
pub fn compute_drag_create_range_max(
    anchor_min: u16,
    current_min: u16,
    step: u16,
    max_mins: u16,
) -> (u16, u16) {
    let hi = max_mins.clamp(DAY_MINUTES, MAX_DAY_END_MINS);
    let min_dur = step.max(MIN_EVENT_DURATION_MINS);
    if current_min >= anchor_min {
        let start = anchor_min.min(
            hi.saturating_sub(min_dur)
                .min(DAY_MINUTES.saturating_sub(MIN_EVENT_DURATION_MINS)),
        );
        let end = current_min.max(start + min_dur).min(hi);
        (start, end)
    } else {
        let end = anchor_min.clamp(min_dur, hi);
        let start = current_min
            .min(end.saturating_sub(min_dur))
            .min(DAY_MINUTES.saturating_sub(MIN_EVENT_DURATION_MINS));
        (start, end)
    }
}

/// 空白时段按住拖拉创建：支持向下或向上双向拉框，最小生成 `step.max(15)` 分钟。
pub fn compute_drag_create_range(anchor_min: u16, current_min: u16, step: u16) -> (u16, u16) {
    compute_drag_create_range_max(anchor_min, current_min, step, DAY_MINUTES)
}

/// 拉伸全天通栏右边缘：结束日期不得早于起始日期。
pub fn compute_allday_span_resize(start_date: NaiveDate, target_date: NaiveDate) -> NaiveDate {
    target_date.max(start_date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Recurrence;

    fn sample_event(
        id: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
        all_day: bool,
        start_min: u16,
        end_min: u16,
        recurrence: Recurrence,
    ) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: id.into(),
            notes: String::new(),
            start_date,
            end_date,
            all_day,
            start_min,
            end_min,
            color: CalendarColor::Mint,
            recurrence,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: crate::model::PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        }
    }

    #[test]
    fn all_day_multi_day_spanning_packs_into_lanes() {
        let d0 = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let days: Vec<NaiveDate> = (0..8)
            .map(|i| d0 + chrono::Duration::days(i))
            .collect();
        let events = vec![
            sample_event("a", days[4], days[5], true, 0, 0, Recurrence::None),
            sample_event("b", days[3], days[4], true, 0, 0, Recurrence::None),
        ];
        let (spans, lane_count) = layout_all_day(&events, &days);
        assert_eq!(lane_count, 2);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].col_start, 3);
        assert_eq!(spans[0].col_span, 2);
    }

    #[test]
    fn overlapping_timed_events_split_into_side_by_side_columns() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let events = vec![
            sample_event("ski", d, d, false, 12 * 60, 16 * 60, Recurrence::None),
            sample_event("felix", d, d, false, 13 * 60 + 30, 14 * 60 + 30, Recurrence::None),
            sample_event("dinner", d, d, false, 18 * 60, 20 * 60, Recurrence::None),
        ];
        let placed = layout_day_timed(&events, d, false);
        assert_eq!(placed.len(), 3);
        assert_eq!(placed[0].sub_cols, 2);
        assert_eq!(placed[1].sub_cols, 2);
        assert_ne!(placed[0].sub_col, placed[1].sub_col);
        assert_eq!(placed[2].sub_cols, 1);
    }

    #[test]
    fn late_night_same_day_extension_merges_and_splits_cleanly() {
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        // 23:00 至次日 01:00（1380..1500）
        let ev = sample_event("late", d1, d1, false, 23 * 60, 25 * 60, Recurrence::None);
        let events = vec![ev];

        // 开启「日终 +1:00 (25h)」：完整显示在 d1 同一天，d2 不重复出现
        let d1_ext = layout_day_timed_ext(&events, d1, false, 25 * 60);
        let d2_ext = layout_day_timed_ext(&events, d2, false, 25 * 60);
        assert_eq!(d1_ext.len(), 1);
        assert_eq!(d1_ext[0].start_min, 23 * 60);
        assert_eq!(d1_ext[0].end_min, 25 * 60);
        assert!(d2_ext.is_empty());

        // 关闭延展「0:00 (24h)」：优雅拆分为 d1 23:00-24:00 与 d2 0:00-1:00
        let d1_std = layout_day_timed_ext(&events, d1, false, 24 * 60);
        let d2_std = layout_day_timed_ext(&events, d2, false, 24 * 60);
        assert_eq!(d1_std.len(), 1);
        assert_eq!(d1_std[0].start_min, 23 * 60);
        assert_eq!(d1_std[0].end_min, 24 * 60);
        assert_eq!(d2_std.len(), 1);
        assert_eq!(d2_std[0].start_min, 0);
        assert_eq!(d2_std[0].end_min, 60);

        // 拖拽拉伸允许突破 24:00 到 +1:00
        assert_eq!(compute_resize_bottom_max(23 * 60, 25 * 60, 25 * 60), 25 * 60);
        assert_eq!(clamp_move_range_max(23 * 60, 120, 15, 25 * 60), (23 * 60, 25 * 60));
    }

    #[test]
    fn weekday_recurrence_skips_weekend() {
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let sat = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let tue = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        assert!(Recurrence::Weekdays.matches_day(mon, tue));
        assert!(!Recurrence::Weekdays.matches_day(mon, sat));
    }

    #[test]
    fn drag_snap_and_clamping_math() {
        assert_eq!(snap_minutes(607.0, 15), 600);
        assert_eq!(snap_minutes(608.0, 15), 615);
        assert_eq!(snap_minutes(608.0, 5), 610);
        assert_eq!(snap_minutes(-20.0, 15), 0);
        assert_eq!(snap_minutes(1500.0, 15), 1440);

        // 移动撞底边界时保留原始时长 120 分钟
        assert_eq!(clamp_move_range(1380, 120, 15), (1320, 1440));
        assert_eq!(clamp_move_range(-30, 90, 15), (0, 90));

        // 顶/底边拉伸保持最短 15 分钟
        assert_eq!(compute_resize_bottom(600, 605), 615);
        assert_eq!(compute_resize_top(660, 655), 645);

        // 双向拉框创建
        assert_eq!(compute_drag_create_range(600, 690, 15), (600, 690));
        assert_eq!(compute_drag_create_range(600, 510, 15), (510, 600));
        assert_eq!(compute_drag_create_range(600, 600, 15), (600, 615));

        // 列索引映射
        assert_eq!(x_to_day_index(0.0, 800.0, 8), 0);
        assert_eq!(x_to_day_index(150.0, 800.0, 8), 1);
        assert_eq!(x_to_day_index(999.0, 800.0, 8), 7);
    }

    #[test]
    fn adaptive_layout_clusters_on_vertical_and_horizontal_pinch() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        let events = vec![
            sample_event("planning", d, d, false, 10 * 60, 10 * 60 + 30, Recurrence::None),
            sample_event("lunch", d, d, false, 12 * 60, 13 * 60, Recurrence::None),
            sample_event("review", d, d, false, 13 * 60, 15 * 60, Recurrence::None),
        ];

        // 宽松单日：3 条日程全展开
        let roomy = layout_day_timed_adaptive(&events, d, false, 64.0, 320.0);
        assert_eq!(roomy.len(), 3);

        // 纵向捏紧到 26px/h：12:00-13:00 与 13:00-15:00 自动合并为 `2 events (12:00-15:00)`
        let pinched = layout_day_timed_adaptive(&events, d, false, 26.0, 320.0);
        assert_eq!(pinched.len(), 2);
        assert!(matches!(
            &pinched[1].kind,
            AdaptiveBlockKind::Cluster { count: 2, .. }
        ));
        assert_eq!(pinched[1].start_min, 12 * 60);
        assert_eq!(pinched[1].end_min, 15 * 60);

        // 横向捏成 6 天窄列（58px）且有重叠：自动合并为 1 个簇
        let overlapping = vec![
            sample_event("wfh", d, d, false, 9 * 60, 17 * 60, Recurrence::None),
            sample_event("sync", d, d, false, 10 * 60, 11 * 60, Recurrence::None),
        ];
        let narrow = layout_day_timed_adaptive(&overlapping, d, false, 52.0, 58.0);
        assert_eq!(narrow.len(), 1);
        assert!(matches!(
            &narrow[0].kind,
            AdaptiveBlockKind::Cluster { count: 2, .. }
        ));
    }

    #[test]
    fn month_grid_and_week_layout_handle_spans_and_focus_mask() {
        let grid = month_grid_dates(2026, 12);
        assert_eq!(grid.len() % 7, 0);
        assert!(grid.len() >= 35);
        assert_eq!(grid[0].weekday(), Weekday::Mon);
        assert_eq!(grid.last().unwrap().weekday(), Weekday::Sun);

        let w0: [NaiveDate; 7] = grid[0..7].try_into().unwrap();
        let d_tue = w0[1];
        let d_thu = w0[3];
        let mut sec1 = sample_event("s1", d_tue, d_tue, false, 9 * 60, 10 * 60, Recurrence::None);
        sec1.secondary = true;
        let mut sec2 = sample_event("s2", d_tue, d_tue, false, 14 * 60, 15 * 60, Recurrence::None);
        sec2.secondary = true;
        let events = vec![
            sample_event("trip", d_tue, d_thu, true, 0, 0, Recurrence::None),
            sample_event("main", d_tue, d_tue, false, 11 * 60, 12 * 60, Recurrence::None),
            sec1,
            sec2,
        ];

        let week = layout_month_week(&events, w0, true);
        assert_eq!(week.all_day_lanes, 1);
        assert_eq!(week.all_day_spans.len(), 1);
        assert_eq!(week.all_day_spans[0].col_start, 1);
        assert_eq!(week.all_day_spans[0].col_span, 3);
        // 1 主日程 + 1 次要折叠簇
        assert_eq!(week.day_timed[1].len(), 2);
        assert!(matches!(
            &week.day_timed[1][0],
            MonthTimedItem::SecondaryCluster { count: 2, .. }
        ));
    }

    #[test]
    fn year_index_aggregates_bands_and_dots_fast() {
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let mut ev_band = sample_event("holiday", d1, d2, true, 0, 0, Recurrence::None);
        ev_band.color = CalendarColor::Amber;
        let mut ev_timed = sample_event("meet", d1, d1, false, 10 * 60, 11 * 60, Recurrence::None);
        ev_timed.color = CalendarColor::Mint;
        let mut ev_weekly = sample_event(
            "standup",
            NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
            false,
            9 * 60,
            9 * 60 + 30,
            Recurrence::Weekly,
        );
        ev_weekly.color = CalendarColor::Lavender;

        let idx = build_year_index(2026, &[ev_band, ev_timed, ev_weekly], false);
        assert_eq!(idx.months.len(), 12);
        let dec = &idx.months[11];
        assert_eq!(dec.month, 12);
        assert_eq!(dec.days_in_month, 31);
        let c23 = &dec.days[22];
        let c24 = &dec.days[23];
        let c25 = &dec.days[24];
        assert!(c23.multi_day_band.is_some());
        assert!(!c23.multi_day_band.as_ref().unwrap().continues_left);
        assert!(c23.multi_day_band.as_ref().unwrap().continues_right);
        assert!(c24.multi_day_band.as_ref().unwrap().continues_left);
        assert!(c24.multi_day_band.as_ref().unwrap().continues_right);
        assert!(c25.multi_day_band.as_ref().unwrap().continues_left);
        assert!(!c25.multi_day_band.as_ref().unwrap().continues_right);
        assert!(c23.dots.contains(&CalendarColor::Mint));
        // Dec 7, 14, 21, 28 should have the weekly event
        assert!(dec.days[6].dots.contains(&CalendarColor::Lavender));
        assert!(dec.days[27].dots.contains(&CalendarColor::Lavender));
    }

    #[test]
    fn focus_mask_groups_using_prep_time_and_events_for_day_sorted() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let mut s1 = sample_event("s1", d, d, false, 9 * 60, 10 * 60, Recurrence::None);
        s1.secondary = true;
        let mut s2 = sample_event("s2", d, d, false, 11 * 60, 12 * 60, Recurrence::None);
        s2.secondary = true;
        s2.prep_mins = 45;
        s2.prep_kind = crate::model::PrepKind::Drive;
        // s1 ends 10:00, s2 starts 11:00 (gap 60m > 30m), but prep starts 10:15 (gap 15m <= 30m)
        let blocks = layout_day_timed_ext(&[s1.clone(), s2.clone()], d, true, 24 * 60);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(blocks[0].kind, GridBlockKind::Cluster { count: 2 }));

        let mut all_day = sample_event("ad", d, d, true, 0, 0, Recurrence::None);
        all_day.title = "全天".into();
        let mut b = sample_event("b", d, d, false, 8 * 60, 9 * 60, Recurrence::None);
        b.title = "Zulu".into();
        let mut a = sample_event("a", d, d, false, 10 * 60, 11 * 60, Recurrence::None);
        a.title = "Alpha".into();
        let sorted = events_for_day_sorted(&[b, a, all_day], d, MonthSortOrder::Title);
        assert_eq!(sorted[0].id, "ad");
        assert_eq!(sorted[1].id, "a");
        assert_eq!(sorted[2].id, "b");
    }

    #[test]
    fn layout_days_timed_batch_matches_single_day_ext_byte_for_byte() {
        let d0 = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let days: Vec<NaiveDate> = (0..7).map(|i| d0 + Duration::days(i)).collect();
        let prev = d0 - Duration::days(1);

        let mut sec1 = sample_event("sec1", days[2], days[2], false, 9 * 60, 10 * 60, Recurrence::None);
        sec1.secondary = true;
        let mut sec2 = sample_event("sec2", days[2], days[2], false, 11 * 60, 12 * 60, Recurrence::None);
        sec2.secondary = true;
        sec2.prep_mins = 45;
        sec2.prep_kind = crate::model::PrepKind::Drive;

        let mut prep_ev = sample_event("prep", days[1], days[1], false, 10 * 60, 11 * 60, Recurrence::None);
        prep_ev.prep_mins = 30;
        prep_ev.prep_kind = crate::model::PrepKind::Transit;

        let events = vec![
            // Overnight starting the day BEFORE days[0] (tail lands on days[0] when limit == 24h)
            sample_event("prev_night", prev, prev, false, 23 * 60, 26 * 60, Recurrence::None),
            // Overnight inside window
            sample_event("mid_night", days[3], days[3], false, 22 * 60 + 30, 25 * 60 + 30, Recurrence::None),
            // Overnight on last day (tail outside window)
            sample_event("last_night", days[6], days[6], false, 23 * 60, 25 * 60, Recurrence::None),
            // Recurring daily overnight
            sample_event("rec_night", days[0], days[0], false, 23 * 60 + 15, 25 * 60, Recurrence::Daily),
            // Recurring weekdays
            sample_event("standup", days[0], days[0], false, 9 * 60 + 30, 10 * 60, Recurrence::Weekdays),
            // Overlapping regular events
            sample_event("ov1", days[1], days[1], false, 9 * 60 + 45, 11 * 60 + 30, Recurrence::None),
            prep_ev,
            sec1,
            sec2,
            // All-day event (must be ignored)
            sample_event("allday", days[0], days[3], true, 0, 0, Recurrence::None),
            // Out-of-range future event
            sample_event("future", d0 + Duration::days(20), d0 + Duration::days(20), false, 8 * 60, 9 * 60, Recurrence::Daily),
        ];

        for &focus_mask in &[false, true] {
            for &day_end_mins in &[24 * 60, 25 * 60, 26 * 60] {
                let batch = layout_days_timed_batch(&events, &days, focus_mask, day_end_mins);
                assert_eq!(batch.len(), days.len());
                for (i, &day) in days.iter().enumerate() {
                    let single = layout_day_timed_ext(&events, day, focus_mask, day_end_mins);
                    assert_eq!(
                        serde_json::to_vec(&batch[i]).unwrap(),
                        serde_json::to_vec(&single).unwrap(),
                        "mismatch on day {day} focus_mask={focus_mask} day_end_mins={day_end_mins}"
                    );
                }
            }
        }

        // Non-contiguous days fallback also matches identically
        let sparse_days = vec![days[5], days[0], days[3]];
        let sparse_batch = layout_days_timed_batch(&events, &sparse_days, true, 24 * 60);
        for (i, &day) in sparse_days.iter().enumerate() {
            let single = layout_day_timed_ext(&events, day, true, 24 * 60);
            assert_eq!(
                serde_json::to_vec(&sparse_batch[i]).unwrap(),
                serde_json::to_vec(&single).unwrap()
            );
        }

        // Empty days slice
        assert!(layout_days_timed_batch(&events, &[], false, 24 * 60).is_empty());
    }

    #[test]
    fn extreme_years_and_late_night_2355_and_multiday_month_week_behave_safely() {
        // 1. Extreme years and out-of-range months never panic
        for &(y, m) in &[(i32::MIN, 0), (0, 13), (9999, 12), (i32::MAX, 12)] {
            let grid = month_grid_dates(y, m);
            assert!(!grid.is_empty());
            assert_eq!(grid.len() % 7, 0);
        }
        for y in [i32::MIN, -1, 0, 1, 9999, i32::MAX] {
            let idx = build_year_index(y, &[], false);
            assert_eq!(idx.months.len(), 12);
            assert!((1..=9999).contains(&idx.year));
        }

        // 2. Overnight event starting at 23:55 with day_end_mins == 1440 never bleeds past DAY_MINUTES
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let late_ev = sample_event("late2355", d1, d1, false, 23 * 60 + 55, 25 * 60, Recurrence::None);
        let d1_blocks = layout_day_timed_ext(std::slice::from_ref(&late_ev), d1, false, DAY_MINUTES);
        let d2_blocks = layout_day_timed_ext(std::slice::from_ref(&late_ev), d2, false, DAY_MINUTES);
        assert_eq!(d1_blocks.len(), 1);
        assert_eq!(d1_blocks[0].start_min, 23 * 60 + 55);
        assert_eq!(d1_blocks[0].end_min, DAY_MINUTES);
        assert_eq!(d2_blocks.len(), 1);
        assert_eq!(d2_blocks[0].start_min, 0);
        assert_eq!(d2_blocks[0].end_min, 60);

        let batch = layout_days_timed_batch(std::slice::from_ref(&late_ev), &[d1, d2], false, DAY_MINUTES);
        assert_eq!(batch[0][0].end_min, DAY_MINUTES);
        assert_eq!(batch[1][0].end_min, 60);

        let adaptive = layout_days_timed_adaptive_batch(
            std::slice::from_ref(&late_ev),
            &[d1, d2],
            false,
            56.0,
            200.0,
            DAY_MINUTES,
        );
        assert_eq!(adaptive[0][0].end_min, DAY_MINUTES);
        assert_eq!(adaptive[1][0].end_min, 60);

        // 3. layout_month_week_with_sort includes multi-day timed events on every spanned day
        //    and computes SecondaryCluster end_min with effective_end_min()
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let week_days: [NaiveDate; 7] = std::array::from_fn(|i| mon + Duration::days(i as i64));
        let multiday_timed = sample_event(
            "night-shift",
            week_days[1],
            week_days[2],
            false,
            22 * 60,
            8 * 60,
            Recurrence::None,
        );
        let mut sec_a = sample_event("sa", week_days[0], week_days[0], false, 22 * 60, 23 * 60, Recurrence::None);
        sec_a.secondary = true;
        let mut sec_b = sample_event("sb", week_days[0], week_days[1], false, 23 * 60, 60, Recurrence::None);
        sec_b.secondary = true;
        let wk = layout_month_week_with_sort(
            &[multiday_timed, sec_a, sec_b],
            week_days,
            true,
            MonthSortOrder::Time,
        );
        // night-shift appears on both week_days[1] and week_days[2]
        assert!(wk.day_timed[1]
            .iter()
            .any(|item| matches!(item, MonthTimedItem::Event(e) if e.id == "night-shift")));
        assert!(wk.day_timed[2]
            .iter()
            .any(|item| matches!(item, MonthTimedItem::Event(e) if e.id == "night-shift")));
        // SecondaryCluster on week_days[0] uses effective_end_min() -> 25:00 (1500), not 23:15
        let cluster = wk.day_timed[0]
            .iter()
            .find_map(|item| match item {
                MonthTimedItem::SecondaryCluster { start_min, end_min, count } => {
                    Some((*count, *start_min, *end_min))
                }
                _ => None,
            })
            .expect("secondary cluster present");
        assert_eq!(cluster, (2, 22 * 60, 25 * 60));
    }

    #[test]
    fn layout_and_year_index_support_advanced_recurrence_rules() {
        use crate::model::{MonthlyRuleMode, RecurrenceEnd, RecurrenceRule};

        let mut biweekly_tuth = sample_event(
            "tuth",
            NaiveDate::from_ymd_opt(2026, 1, 6).unwrap(), // Tue
            NaiveDate::from_ymd_opt(2026, 1, 6).unwrap(),
            false,
            10 * 60,
            11 * 60,
            Recurrence::Weekly,
        );
        biweekly_tuth.color = CalendarColor::Sky;
        biweekly_tuth.recurrence_rule = Some(RecurrenceRule {
            interval: 2,
            by_weekdays: (1 << 1) | (1 << 3), // Tue + Thu
            exdates: vec![NaiveDate::from_ymd_opt(2026, 1, 8).unwrap()],
            ..Default::default()
        });

        let mut last_fri = sample_event(
            "last-fri",
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            true,
            0,
            0,
            Recurrence::Monthly,
        );
        last_fri.color = CalendarColor::Amber;
        last_fri.recurrence_rule = Some(RecurrenceRule {
            monthly_mode: MonthlyRuleMode::NthWeekday {
                nth: -1,
                weekday: 4,
            },
            ..Default::default()
        });

        let mut yearly_leap = sample_event(
            "leap-anniv",
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap(),
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap(),
            false,
            18 * 60,
            19 * 60,
            Recurrence::Yearly,
        );
        yearly_leap.color = CalendarColor::Rose;
        yearly_leap.recurrence_rule = Some(RecurrenceRule {
            end: RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
            ..Default::default()
        });

        let events = vec![biweekly_tuth, last_fri, yearly_leap];

        let days = vec![
            NaiveDate::from_ymd_opt(2026, 1, 6).unwrap(),  // Tue wk0 -> hit
            NaiveDate::from_ymd_opt(2026, 1, 8).unwrap(),  // Thu wk0 -> exdate!
            NaiveDate::from_ymd_opt(2026, 1, 13).unwrap(), // Tue wk1 -> skipped (interval=2)
            NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(), // Tue wk2 -> hit
            NaiveDate::from_ymd_opt(2026, 1, 22).unwrap(), // Thu wk2 -> hit
        ];
        let timed = layout_days_timed_batch(&events, &days, false, DAY_MINUTES);
        assert_eq!(timed[0].len(), 1);
        assert!(timed[1].is_empty());
        assert!(timed[2].is_empty());
        assert_eq!(timed[3].len(), 1);
        assert_eq!(timed[4].len(), 1);

        let adaptive =
            layout_days_timed_adaptive_batch(&events, &days, false, 56.0, 200.0, DAY_MINUTES);
        assert_eq!(adaptive[0].len(), 1);
        assert!(adaptive[1].is_empty());
        assert!(adaptive[2].is_empty());
        assert_eq!(adaptive[3].len(), 1);

        let jan_end_week = [
            NaiveDate::from_ymd_opt(2026, 1, 26).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 27).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 28).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 29).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 30).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
        ];
        let (ad_spans, _) = layout_all_day(&events, &jan_end_week);
        assert_eq!(ad_spans.len(), 1);
        assert_eq!(ad_spans[0].col_start, 4);

        let feb28 = NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();
        let day_list = events_for_day_sorted(&events, feb28, MonthSortOrder::Time);
        assert!(day_list.iter().any(|e| e.id == "leap-anniv"));

        let year_idx = build_year_index(2026, &events, false);
        assert!(year_idx.months[0].days[5].dots.contains(&CalendarColor::Sky));
        assert!(!year_idx.months[0].days[7].dots.contains(&CalendarColor::Sky));
        assert!(year_idx.months[0].days[29].dots.contains(&CalendarColor::Amber));
        assert!(year_idx.months[1].days[27].dots.contains(&CalendarColor::Rose));
    }
}

// ───────────────────────── 月视图与年视图核心布局与预聚合 ─────────────────────────

/// 月视图单元格内的定时条目（单条日程或隐私模式下折叠后的次要簇）。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum MonthTimedItem {
    Event(CalendarEvent),
    SecondaryCluster {
        count: usize,
        start_min: u16,
        end_min: u16,
    },
}

/// 月视图单周行（7 列）布局结果：顶部连贯跨天全天通道 + 每日有序定时日程列表。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonthWeekLayout {
    pub days: [NaiveDate; 7],
    pub all_day_spans: Vec<AllDaySpan>,
    pub all_day_lanes: usize,
    pub day_timed: [Vec<MonthTimedItem>; 7],
}

/// 年视图单日上的跨多天全天事件连贯色带片段。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YearBandCell {
    pub event_id: String,
    pub color: CalendarColor,
    pub continues_left: bool,
    pub continues_right: bool,
}

/// 年视图单日预聚合模型（支持 O(1) 渲染查表）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YearDayCell {
    pub date: NaiveDate,
    pub event_count: usize,
    /// 最多 3 颗按日程色系去重排序后的小圆点
    pub dots: Vec<CalendarColor>,
    /// 若当日命中跨多天全天事件，记录连贯水平色带信息
    pub multi_day_band: Option<YearBandCell>,
}

/// 年视图单月卡片预聚合模型。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YearMonthModel {
    pub year: i32,
    pub month: u32,
    /// 首日之前的周一对齐补空列数（0..=6）
    pub leading_blanks: usize,
    pub days_in_month: u32,
    pub total_events: usize,
    pub days: Vec<YearDayCell>,
}

/// 整年日历索引（供桌面年视图与移动端复用）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YearCalendarIndex {
    pub year: i32,
    pub total_events: usize,
    pub months: Vec<YearMonthModel>,
}

/// 返回指定年月的完整周一对齐网格日期（完整 4–6 周，长度为 7 的倍数）。
pub fn month_grid_dates(year: i32, month: u32) -> Vec<NaiveDate> {
    let clamped_year = year.clamp(1, 9999);
    let clamped_month = month.clamp(1, 12);
    let first = NaiveDate::from_ymd_opt(clamped_year, clamped_month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("2026-01-01 valid"));
    let (ny, nm) = if first.month() == 12 {
        (first.year() + 1, 1)
    } else {
        (first.year(), first.month() + 1)
    };
    let next_month_first =
        NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(first + Duration::days(31));
    let last = next_month_first - Duration::days(1);

    let lead = first.weekday().num_days_from_monday() as i64;
    let start = first - Duration::days(lead);
    let trail = (6 - last.weekday().num_days_from_monday()) as i64;
    let end = last + Duration::days(trail);

    let count = ((end - start).num_days() + 1).max(28) as usize;
    (0..count)
        .map(|i| start + Duration::days(i as i64))
        .collect()
}

/// 列出命中指定日期 `day` 的全部日程（全天跨天置顶，定时按开始时间升序），供单日溢出/速览浮层使用。
pub fn events_for_day(events: &[CalendarEvent], day: NaiveDate) -> Vec<CalendarEvent> {
    events_for_day_sorted(events, day, MonthSortOrder::Time)
}

/// 列出命中指定日期 `day` 的全部日程（全天跨天置顶，定时按 `sort_order` 排序）。
pub fn events_for_day_sorted(
    events: &[CalendarEvent],
    day: NaiveDate,
    sort_order: MonthSortOrder,
) -> Vec<CalendarEvent> {
    let mut out: Vec<CalendarEvent> = events
        .iter()
        .filter(|ev| ev.matches_occurrence(day))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        b.all_day.cmp(&a.all_day).then_with(|| {
            if a.all_day && b.all_day {
                a.start_min
                    .cmp(&b.start_min)
                    .then_with(|| b.end_min.cmp(&a.end_min))
                    .then_with(|| a.title.cmp(&b.title))
            } else {
                compare_month_timed_events(a, b, sort_order)
            }
        })
    });
    out
}

fn color_sort_rank(c: CalendarColor) -> usize {
    CalendarColor::ALL
        .iter()
        .position(|&x| x == c)
        .unwrap_or(CalendarColor::ALL.len())
}

fn calendar_source_sort_key(ev: &CalendarEvent) -> (u8, &str) {
    match ev.external_source.as_deref() {
        None | Some("") => (0, ""),
        Some(s) if s.starts_with("gcal:") => (1, s),
        Some(s) if s.starts_with("icloud:") => (2, s),
        Some(s) => (3, s),
    }
}

fn cmp_str_ci(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a
            .bytes()
            .map(|c| c.to_ascii_lowercase())
            .cmp(b.bytes().map(|c| c.to_ascii_lowercase()));
    }
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

fn compare_month_timed_events(
    a: &CalendarEvent,
    b: &CalendarEvent,
    sort_order: MonthSortOrder,
) -> std::cmp::Ordering {
    let time_cmp = || {
        a.start_min
            .cmp(&b.start_min)
            .then_with(|| b.end_min.cmp(&a.end_min))
            .then_with(|| a.title.cmp(&b.title))
    };
    match sort_order {
        MonthSortOrder::Time => time_cmp(),
        MonthSortOrder::Color => color_sort_rank(a.color)
            .cmp(&color_sort_rank(b.color))
            .then_with(time_cmp),
        MonthSortOrder::Title => cmp_str_ci(&a.title, &b.title).then_with(time_cmp),
        MonthSortOrder::Calendar => calendar_source_sort_key(a)
            .cmp(&calendar_source_sort_key(b))
            .then_with(|| color_sort_rank(a.color).cmp(&color_sort_rank(b.color)))
            .then_with(time_cmp),
    }
}

/// 计算月视图单周 7 天的全天跨天通道与每日定时日程列表（默认按时间排序）。
pub fn layout_month_week(
    events: &[CalendarEvent],
    days: [NaiveDate; 7],
    focus_mask: bool,
) -> MonthWeekLayout {
    layout_month_week_with_sort(events, days, focus_mask, MonthSortOrder::Time)
}

/// 计算月视图单周 7 天的全天跨天通道与每日定时日程列表（支持按时间/颜色/标题/日历排序）。
pub fn layout_month_week_with_sort(
    events: &[CalendarEvent],
    days: [NaiveDate; 7],
    focus_mask: bool,
    sort_order: MonthSortOrder,
) -> MonthWeekLayout {
    let (all_day_spans, all_day_lanes) = layout_all_day(events, &days);
    let mut day_timed: [Vec<MonthTimedItem>; 7] = std::array::from_fn(|_| Vec::new());

    for (col, &day) in days.iter().enumerate() {
        let mut timed: Vec<CalendarEvent> = events
            .iter()
            .filter(|ev| !ev.all_day && ev.matches_occurrence(day))
            .cloned()
            .collect();
        timed.sort_by(|a, b| compare_month_timed_events(a, b, sort_order));

        if focus_mask {
            let mut secondary: Vec<CalendarEvent> = Vec::new();
            let mut primary: Vec<MonthTimedItem> = Vec::new();
            for ev in timed {
                if ev.secondary {
                    secondary.push(ev);
                } else {
                    primary.push(MonthTimedItem::Event(ev));
                }
            }
            if secondary.len() >= 2 {
                let start_min = secondary.iter().map(|e| e.start_min).min().unwrap_or(0);
                let end_min = secondary
                    .iter()
                    .map(|e| e.effective_end_min())
                    .max()
                    .unwrap_or(start_min + 30);
                let cluster = MonthTimedItem::SecondaryCluster {
                    count: secondary.len(),
                    start_min,
                    end_min,
                };
                if sort_order == MonthSortOrder::Time {
                    let pos = primary
                        .iter()
                        .position(|item| match item {
                            MonthTimedItem::Event(e) => e.start_min > start_min,
                            MonthTimedItem::SecondaryCluster { start_min: s, .. } => *s > start_min,
                        })
                        .unwrap_or(primary.len());
                    primary.insert(pos, cluster);
                } else {
                    primary.push(cluster);
                }
            } else if let Some(ev) = secondary.into_iter().next() {
                if sort_order == MonthSortOrder::Time {
                    let s = ev.start_min;
                    let pos = primary
                        .iter()
                        .position(|item| match item {
                            MonthTimedItem::Event(e) => e.start_min > s,
                            MonthTimedItem::SecondaryCluster { start_min: sm, .. } => *sm > s,
                        })
                        .unwrap_or(primary.len());
                    primary.insert(pos, MonthTimedItem::Event(ev));
                } else {
                    primary.push(MonthTimedItem::Event(ev));
                }
            }
            day_timed[col] = primary;
        } else {
            day_timed[col] = timed.into_iter().map(MonthTimedItem::Event).collect();
        }
    }

    MonthWeekLayout {
        days,
        all_day_spans,
        all_day_lanes,
        day_timed,
    }
}

/// 单次扫描预聚合整年 12 个月的每日日程点与跨天全天色带（O(事件 × 活跃天数)，避免渲染期逐日扫全表）。
pub fn build_year_index(
    year: i32,
    events: &[CalendarEvent],
    focus_mask: bool,
) -> YearCalendarIndex {
    let clamped_year = year.clamp(1, 9999);
    let jan1 = NaiveDate::from_ymd_opt(clamped_year, 1, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("2026-01-01 valid"));
    let eff_year = jan1.year();
    let next_jan1 = NaiveDate::from_ymd_opt(eff_year + 1, 1, 1)
        .unwrap_or_else(|| jan1 + Duration::days(365));
    let dec31 = next_jan1 - Duration::days(1);
    let total_days = (next_jan1 - jan1).num_days().max(365) as usize;

    let mut cells: Vec<YearDayCell> = (0..total_days)
        .map(|i| YearDayCell {
            date: jan1 + Duration::days(i as i64),
            event_count: 0,
            dots: Vec::new(),
            multi_day_band: None,
        })
        .collect();
    // 记录每个格子当前色带的跨天数，优先保留跨度更长的全天周期（如长假/大项目）
    let mut band_span_len: Vec<i64> = vec![0; total_days];

    let push_dot = |dots: &mut Vec<CalendarColor>, color: CalendarColor| {
        if dots.len() < 3 && !dots.contains(&color) {
            dots.push(color);
        }
    };

    for ev in events {
        let dot_color = if focus_mask && ev.secondary {
            CalendarColor::Slate
        } else {
            ev.color
        };

        if ev.recurrence.is_recurring() {
            for d in crate::recurrence::occurrence_dates_in_range(ev, jan1, dec31) {
                let idx = (d - jan1).num_days() as usize;
                if idx < cells.len() {
                    cells[idx].event_count += 1;
                    push_dot(&mut cells[idx].dots, dot_color);
                }
            }
            continue;
        }

        let ev_end = ev.end_date.max(ev.start_date);
        if ev_end < jan1 || ev.start_date > dec31 {
            continue;
        }
        let clipped_start = ev.start_date.max(jan1);
        let clipped_end = ev_end.min(dec31);
        let span_days = (ev_end - ev.start_date).num_days() + 1;
        let is_multi_day_band = ev.all_day && span_days >= 2;

        let mut d = clipped_start;
        while d <= clipped_end {
            let idx = (d - jan1).num_days() as usize;
            cells[idx].event_count += 1;
            if is_multi_day_band {
                if span_days > band_span_len[idx] {
                    let prev_d = d - Duration::days(1);
                    let next_d = d + Duration::days(1);
                    let continues_left =
                        d > ev.start_date && prev_d.month() == d.month() && d.weekday() != Weekday::Mon;
                    let continues_right =
                        d < ev_end && next_d.month() == d.month() && d.weekday() != Weekday::Sun;
                    band_span_len[idx] = span_days;
                    cells[idx].multi_day_band = Some(YearBandCell {
                        event_id: ev.id.clone(),
                        color: dot_color,
                        continues_left,
                        continues_right,
                    });
                }
            } else {
                push_dot(&mut cells[idx].dots, dot_color);
            }
            d += Duration::days(1);
        }
    }

    let mut months = Vec::with_capacity(12);
    let mut year_total = 0usize;
    let mut cursor = 0usize;
    for m in 1..=12u32 {
        let first = NaiveDate::from_ymd_opt(eff_year, m, 1).unwrap_or(jan1);
        let next_first = if m == 12 {
            next_jan1
        } else {
            NaiveDate::from_ymd_opt(eff_year, m + 1, 1).unwrap_or(next_jan1)
        };
        let days_in_month = (next_first - first).num_days().max(0) as u32;
        let leading_blanks = first.weekday().num_days_from_monday() as usize;
        let end_idx = (cursor + days_in_month as usize).min(cells.len());
        let slice = cells[cursor..end_idx].to_vec();
        cursor = end_idx;
        let m_total: usize = slice.iter().map(|c| c.event_count).sum();
        year_total += m_total;
        months.push(YearMonthModel {
            year: eff_year,
            month: m,
            leading_blanks,
            days_in_month,
            total_events: m_total,
            days: slice,
        });
    }

    YearCalendarIndex {
        year: eff_year,
        total_events: year_total,
        months,
    }
}
