use chrono::{Duration, NaiveDate};
use gpui::{Pixels, Point};

use day0_core::model::{CalendarColor, CalendarEvent, Recurrence};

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
    /// 轻浮层锚点（窗口坐标）；None 表示居中弹出（例如顶栏 `+` 或快捷键 `N`）
    pub anchor: Option<Point<Pixels>>,
}

impl EventDraft {
    pub fn new_range(
        date: NaiveDate,
        start_min: u16,
        end_min: u16,
        anchor: Option<Point<Pixels>>,
    ) -> Self {
        let clamped_start = start_min.min(24 * 60 - 15);
        let clamped_end = end_min.max(clamped_start + 15).min(24 * 60);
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
            end_min: ev.end_min.max(ev.start_min + 15),
            color: ev.color,
            recurrence: ev.recurrence,
            todo_id: ev.todo_id.clone(),
            completed: ev.completed,
            secondary: ev.secondary,
            icon: ev.icon.clone(),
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

    pub fn set_duration(&mut self, mins: u16) {
        let max_dur = (24 * 60_u16).saturating_sub(self.start_min).max(15);
        let next = mins.clamp(15, max_dur);
        self.end_min = (self.start_min + next).min(24 * 60);
    }

    pub fn shift_end_min(&mut self, delta: i32) {
        let next_end = (self.end_min as i32 + delta)
            .clamp((self.start_min + 15) as i32, (24 * 60) as i32) as u16;
        self.end_min = next_end;
    }

    pub fn shift_start_min(&mut self, delta: i32) {
        let duration = self.duration_mins();
        let next_start = (self.start_min as i32 + delta).clamp(0, (24 * 60 - 15) as i32) as u16;
        self.start_min = next_start;
        self.end_min = (next_start + duration).min(24 * 60);
    }

    pub fn adjust_duration(&mut self, delta: i32) {
        let cur = self.end_min.saturating_sub(self.start_min).max(15) as i32;
        let next_dur = (cur + delta).clamp(15, (24 * 60 - self.start_min) as i32) as u16;
        self.end_min = (self.start_min + next_dur).min(24 * 60);
    }

    pub fn into_event(self, title: String, notes: String) -> CalendarEvent {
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
            end_min: self.end_min.max(self.start_min + 15).min(24 * 60),
            color: self.color,
            recurrence: self.recurrence,
            todo_id: self.todo_id,
            completed: self.completed,
            secondary: self.secondary,
            icon: self.icon,
        }
    }
}
