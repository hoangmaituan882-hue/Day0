use chrono::NaiveDate;

use crate::model::{CalendarColor, CalendarEvent};

/// 跨天全天通栏条目的布局几何。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllDaySpan {
    pub event_id: String,
    pub title: String,
    pub color: CalendarColor,
    pub col_start: usize,
    pub col_span: usize,
    pub lane: usize,
    pub total_days: usize,
    pub continues_left: bool,
    pub continues_right: bool,
}

/// 单日时间网格中的放置块（支持真实日程卡，也支持折叠忙碌汇总块）。
#[derive(Clone, Debug)]
pub enum GridBlockKind {
    Event {
        event: CalendarEvent,
    },
    Cluster {
        count: usize,
    },
}

#[derive(Clone, Debug)]
pub struct PlacedGridBlock {
    pub kind: GridBlockKind,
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
                if ev.recurrence.matches_day(ev.start_date, day) {
                    raw.push(AllDaySpan {
                        event_id: ev.id.clone(),
                        title: ev.title.clone(),
                        color: ev.color,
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

/// 计算单日 `day` 的所有定时日程块（含重复展开、隐私折叠汇总块与重叠自动分列）。
pub fn layout_day_timed(
    events: &[CalendarEvent],
    day: NaiveDate,
    focus_mask: bool,
) -> Vec<PlacedGridBlock> {
    let mut day_events: Vec<CalendarEvent> = events
        .iter()
        .filter(|ev| !ev.all_day && ev.recurrence.matches_day(ev.start_date, day))
        .cloned()
        .collect();

    day_events.sort_by(|a, b| {
        a.start_min
            .cmp(&b.start_min)
            .then_with(|| b.end_min.cmp(&a.end_min))
            .then_with(|| a.title.cmp(&b.title))
    });

    // 当开启「聚焦/折叠次要事件」时，将连续或重叠的 secondary 事件聚合成灰色忙碌汇总块（类似参考图 29 Tue 的 `2 events · 9:30 - 12:00`）
    let mut blocks: Vec<PlacedGridBlock> = Vec::new();
    if focus_mask {
        let mut secondary_bucket: Vec<CalendarEvent> = Vec::new();
        for ev in day_events {
            if ev.secondary {
                secondary_bucket.push(ev);
            } else {
                blocks.push(PlacedGridBlock {
                    start_min: ev.start_min,
                    end_min: ev.end_min.max(ev.start_min + 15),
                    kind: GridBlockKind::Event { event: ev },
                    sub_col: 0,
                    sub_cols: 1,
                });
            }
        }
        // 将时间接近（间隔 <= 30 分钟）的次要事件合并为灰色折叠块
        let mut group: Vec<CalendarEvent> = Vec::new();
        let mut group_end = 0u16;
        let flush_group = |grp: &mut Vec<CalendarEvent>, out: &mut Vec<PlacedGridBlock>| {
            if grp.is_empty() {
                return;
            }
            if grp.len() == 1 {
                let ev = grp.remove(0);
                out.push(PlacedGridBlock {
                    start_min: ev.start_min,
                    end_min: ev.end_min.max(ev.start_min + 15),
                    kind: GridBlockKind::Event { event: ev },
                    sub_col: 0,
                    sub_cols: 1,
                });
            } else {
                let start_min = grp.iter().map(|e| e.start_min).min().unwrap_or(0);
                let end_min = grp
                    .iter()
                    .map(|e| e.end_min.max(e.start_min + 15))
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

        for ev in secondary_bucket {
            if group.is_empty() {
                group_end = ev.end_min.max(ev.start_min + 15);
                group.push(ev);
            } else if ev.start_min <= group_end.saturating_add(30) {
                group_end = group_end.max(ev.end_min.max(ev.start_min + 15));
                group.push(ev);
            } else {
                flush_group(&mut group, &mut blocks);
                group_end = ev.end_min.max(ev.start_min + 15);
                group.push(ev);
            }
        }
        flush_group(&mut group, &mut blocks);
        blocks.sort_by(|a, b| a.start_min.cmp(&b.start_min).then_with(|| b.end_min.cmp(&a.end_min)));
    } else {
        for ev in day_events {
            blocks.push(PlacedGridBlock {
                start_min: ev.start_min,
                end_min: ev.end_min.max(ev.start_min + 15),
                kind: GridBlockKind::Event { event: ev },
                sub_col: 0,
                sub_cols: 1,
            });
        }
    }

    assign_overlap_columns(&mut blocks);
    blocks
}

/// 标准区间图连通分量分列算法：把重叠日程优雅拆成 2~N 个等宽子列（不遮挡、不浪费宽度）。
fn assign_overlap_columns(blocks: &mut [PlacedGridBlock]) {
    let n = blocks.len();
    let mut i = 0;
    while i < n {
        // 找到从 i 开始的连通重叠簇 [i..cluster_end)
        let mut cluster_end = i + 1;
        let mut max_end = blocks[i].end_min;
        while cluster_end < n && blocks[cluster_end].start_min < max_end {
            max_end = max_end.max(blocks[cluster_end].end_min);
            cluster_end += 1;
        }

        // 在簇内贪心分配最左空闲子列
        let mut col_ends: Vec<u16> = Vec::new();
        for blk in &mut blocks[i..cluster_end] {
            let mut placed = None;
            for (c_idx, c_end) in col_ends.iter_mut().enumerate() {
                if *c_end <= blk.start_min {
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

/// 按 `step`（默认 15 分钟，按住 Alt 为 5 分钟）四舍五入磁吸并钳制在 `[0, 1440]`。
pub fn snap_minutes(raw_mins: f32, step: u16) -> u16 {
    let s = step.max(1) as f32;
    let snapped = (raw_mins / s).round() * s;
    snapped.clamp(0.0, DAY_MINUTES as f32) as u16
}

/// 将网格内容区局部 Y 像素转换为磁吸后的分钟数。
pub fn y_to_minutes(local_y: f32, hour_height: f32, step: u16) -> u16 {
    if hour_height <= 0.0 {
        return 0;
    }
    let raw = (local_y / hour_height) * 60.0;
    snap_minutes(raw, step)
}

/// 将网格内容区局部 Y 像素转换为未磁吸的精确分钟数（用于计算抓取相对偏移）。
pub fn y_to_exact_minutes(local_y: f32, hour_height: f32) -> f32 {
    if hour_height <= 0.0 {
        return 0.0;
    }
    ((local_y / hour_height) * 60.0).clamp(0.0, DAY_MINUTES as f32)
}

/// 将多日容器局部 X 像素映射到可见列索引 `0..day_count`。
pub fn x_to_day_index(local_x: f32, total_width: f32, day_count: usize) -> usize {
    if day_count <= 1 || total_width <= 0.0 {
        return 0;
    }
    let ratio = (local_x / total_width).clamp(0.0, 0.99999);
    ((ratio * day_count as f32).floor() as usize).min(day_count - 1)
}

/// 移动卡片时保持原始时长不变，在 0:00 与 24:00 边界优雅钳制。
pub fn clamp_move_range(desired_start_min: i32, duration: u16, step: u16) -> (u16, u16) {
    let dur = duration.clamp(MIN_EVENT_DURATION_MINS, DAY_MINUTES);
    let max_start = DAY_MINUTES.saturating_sub(dur);
    let snapped = snap_minutes(desired_start_min as f32, step).min(max_start);
    (snapped, (snapped + dur).min(DAY_MINUTES))
}

/// 拖拽底边调整结束时间（保持最小时长 15m，不超过 24:00）。
pub fn compute_resize_bottom(orig_start: u16, target_end_raw: u16) -> u16 {
    let min_end = orig_start.saturating_add(MIN_EVENT_DURATION_MINS).min(DAY_MINUTES);
    target_end_raw.clamp(min_end, DAY_MINUTES)
}

/// 拖拽顶边调整开始时间（保持最小时长 15m，不低于 0:00）。
pub fn compute_resize_top(orig_end: u16, target_start_raw: u16) -> u16 {
    let max_start = orig_end.saturating_sub(MIN_EVENT_DURATION_MINS);
    target_start_raw.min(max_start)
}

/// 空白时段按住拖拉创建：支持向下或向上双向拉框，最小生成 `step.max(15)` 分钟。
pub fn compute_drag_create_range(anchor_min: u16, current_min: u16, step: u16) -> (u16, u16) {
    let min_dur = step.max(MIN_EVENT_DURATION_MINS);
    if current_min >= anchor_min {
        let start = anchor_min.min(DAY_MINUTES.saturating_sub(min_dur));
        let end = current_min.max(start + min_dur).min(DAY_MINUTES);
        (start, end)
    } else {
        let end = anchor_min.clamp(min_dur, DAY_MINUTES);
        let start = current_min.min(end.saturating_sub(min_dur));
        (start, end)
    }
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
}
