use chrono::{Duration, NaiveDate};
use gpui::{Pixels, Point};

use day0_core::model::{CalendarColor, CalendarEvent, MAX_DAY_END_MINS, PrepKind, Recurrence};

/// 正在新建或编辑中的日程草稿状态（支持贴靠卡片旁的轻浮层定位）。
#[derive(Clone, Debug)]
pub struct EventDraft {
    pub id: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub all_day: bool,
    pub start_min: u16,
    pub end_min: u16,
    pub color: CalendarColor,
    pub recurrence: Recurrence,
    pub todo_id: Option<String>,
    pub completed: bool,
    pub secondary: bool,
    /// 可选自定义图标标识：`None`=自动匹配，`Some("")`=隐藏，`Some(key)`=手动图标
    pub icon: Option<String>,
    /// 混合卡片模式下的单卡饱和色块标记
    pub solid_accent: bool,
    /// 开始前行程/准备时间（分钟，0 表示无）
    pub prep_mins: u16,
    /// 开始前行程/准备类型
    pub prep_kind: PrepKind,
    /// 单卡斜纹虚线背景样式
    pub striped: bool,
    /// 外部同步来源标识（如 `"gcal:primary"` / `"ics:<feed_id>"`）
    pub external_source: Option<String>,
    /// 外部事件唯一标识
    pub external_id: Option<String>,
    /// 轻浮层锚点（窗口坐标）；None 表示居中弹出（例如顶栏 `+` 或快捷键 `N`）
    pub anchor: Option<Point<Pixels>>,
}

impl EventDraft {
    pub fn new_range(
        date: NaiveDate,
        start_min: u16,
        end_min: u16,
        max_end_min: u16,
        anchor: Option<Point<Pixels>>,
    ) -> Self {
        let hi = max_end_min.clamp(24 * 60, MAX_DAY_END_MINS);
        let clamped_start = start_min.min(24 * 60 - 15);
        let clamped_end = end_min.max(clamped_start + 15).min(hi);
        Self {
            id: None,
            start_date: date,
            end_date: date,
            all_day: false,
            start_min: clamped_start,
            end_min: clamped_end,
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
            anchor,
        }
    }

    pub fn from_event(ev: &CalendarEvent, anchor: Option<Point<Pixels>>) -> Self {
        Self {
            id: Some(ev.id.clone()),
            start_date: ev.start_date,
            end_date: ev.end_date.max(ev.start_date),
            all_day: ev.all_day,
            start_min: ev.start_min,
            end_min: ev.effective_end_min(),
            color: ev.color,
            recurrence: ev.recurrence,
            todo_id: ev.todo_id.clone(),
            completed: ev.completed,
            secondary: ev.secondary,
            icon: ev.icon.clone(),
            solid_accent: ev.solid_accent,
            prep_mins: ev.prep_mins,
            prep_kind: ev.prep_kind,
            striped: ev.striped,
            external_source: ev.external_source.clone(),
            external_id: ev.external_id.clone(),
            anchor,
        }
    }

    pub fn shift_date(&mut self, delta_days: i64) {
        let span = (self.end_date - self.start_date).num_days().max(0);
        self.start_date += Duration::days(delta_days);
        self.end_date = self.start_date + Duration::days(span);
    }

    pub fn adjust_end_span(&mut self, delta_days: i64) {
        let next = self.end_date + Duration::days(delta_days);
        if next >= self.start_date {
            self.end_date = next;
        }
    }

    pub fn duration_mins(&self) -> u16 {
        self.end_min.saturating_sub(self.start_min).max(15)
    }

    #[inline]
    pub fn effective_max_end(&self, max_end_min: u16) -> u16 {
        max_end_min.max(self.end_min).clamp(24 * 60, MAX_DAY_END_MINS)
    }

    pub fn set_duration(&mut self, mins: u16, max_end_min: u16) {
        let hi = self.effective_max_end(max_end_min);
        let max_dur = hi.saturating_sub(self.start_min).max(15);
        let next = mins.clamp(15, max_dur);
        self.end_min = self.start_min.saturating_add(next).min(hi);
    }

    pub fn shift_end_min(&mut self, delta: i32, max_end_min: u16) {
        let hi = self.effective_max_end(max_end_min);
        let min_end = self.start_min.saturating_add(15).min(hi);
        let next_end = (self.end_min as i32 + delta)
            .clamp(min_end as i32, hi as i32) as u16;
        self.end_min = next_end;
    }

    pub fn shift_start_min(&mut self, delta: i32, max_end_min: u16) {
        let hi = self.effective_max_end(max_end_min);
        let duration = self.duration_mins();
        let next_start = (self.start_min as i32 + delta).clamp(0, (24 * 60 - 15) as i32) as u16;
        self.start_min = next_start;
        self.end_min = next_start.saturating_add(duration).min(hi);
    }

    pub fn adjust_duration(&mut self, delta: i32, max_end_min: u16) {
        let hi = self.effective_max_end(max_end_min);
        let cur = self.end_min.saturating_sub(self.start_min).max(15) as i32;
        let max_dur = hi.saturating_sub(self.start_min).max(15) as i32;
        let next_dur = (cur + delta).clamp(15, max_dur) as u16;
        self.end_min = self.start_min.saturating_add(next_dur).min(hi);
    }

    pub fn into_event(self, title: String, notes: String, max_end_min: u16) -> CalendarEvent {
        let hi = self.effective_max_end(max_end_min);
        let id = self
            .id
            .unwrap_or_else(|| format!("ev-{}", uuid::Uuid::new_v4().simple()));
        let end_date = if self.all_day {
            self.end_date.max(self.start_date)
        } else {
            self.start_date
        };
        CalendarEvent {
            id,
            title,
            notes,
            start_date: self.start_date,
            end_date,
            all_day: self.all_day,
            start_min: self.start_min,
            end_min: self.end_min.max(self.start_min.saturating_add(15)).min(hi),
            color: self.color,
            recurrence: self.recurrence,
            todo_id: self.todo_id,
            completed: self.completed,
            secondary: self.secondary,
            icon: self.icon,
            solid_accent: self.solid_accent,
            prep_mins: if self.all_day { 0 } else { self.prep_mins },
            prep_kind: if self.all_day || self.prep_mins == 0 {
                PrepKind::None
            } else {
                self.prep_kind.or_default_prep()
            },
            striped: self.striped,
            external_source: self.external_source,
            external_id: self.external_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft_with_times(start_min: u16, end_min: u16) -> EventDraft {
        let date = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let ev = CalendarEvent {
            id: "ev-late".to_string(),
            title: "Late".to_string(),
            notes: String::new(),
            start_date: date,
            end_date: date,
            all_day: false,
            start_min,
            end_min,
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
        };
        let mut d = EventDraft::from_event(&ev, None);
        d.end_min = end_min;
        d
    }

    #[test]
    fn late_night_start_after_2345_never_panics_on_clamp() {
        for start_min in [1430_u16, 1439_u16] {
            for init_end in [1440_u16, start_min + 15, 1500_u16] {
                let mut d = draft_with_times(start_min, init_end);
                d.shift_end_min(-15, 1440);
                assert!(d.end_min <= MAX_DAY_END_MINS);
                d.shift_end_min(15, 1440);
                assert!(d.end_min <= MAX_DAY_END_MINS);

                let mut d2 = draft_with_times(start_min, init_end);
                d2.adjust_duration(-15, 1440);
                assert!(d2.end_min <= MAX_DAY_END_MINS);
                d2.adjust_duration(30, 1440);
                assert!(d2.end_min <= MAX_DAY_END_MINS);

                let mut d3 = draft_with_times(start_min, init_end);
                d3.set_duration(15, 1440);
                assert!(d3.end_min <= MAX_DAY_END_MINS);
                d3.set_duration(60, 1440);
                assert!(d3.end_min <= MAX_DAY_END_MINS);

                let ev = d3.into_event("Late".to_string(), String::new(), 1440);
                assert!(ev.end_min <= MAX_DAY_END_MINS);
            }
        }
    }
}
