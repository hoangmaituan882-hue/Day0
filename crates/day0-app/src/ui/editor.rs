use chrono::{Datelike, Duration, NaiveDate};
use gpui::{Pixels, Point};

use day0_core::model::{
    AppLang, CalendarColor, CalendarEvent, MAX_DAY_END_MINS, MonthlyRuleMode, PrepKind, Recurrence,
    RecurrenceEnd, RecurrenceRule,
};
use day0_core::recurrence::{
    days_in_month, format_recurrence_summary, weekday_occurrence_in_month,
};

/// 重复下拉菜单中的快捷预设项（与 macOS Calendar HIG 保持一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecurrencePreset {
    None,
    Daily,
    Weekdays,
    Weekly,
    Biweekly,
    Monthly,
    Yearly,
    Custom,
}

impl RecurrencePreset {
    pub const MENU_PRESETS: [Self; 7] = [
        Self::None,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Biweekly,
        Self::Monthly,
        Self::Yearly,
    ];
}

/// 按自然月偏移日期并自动将月末钳制至目标月最大天数。
pub fn shift_date_months(date: NaiveDate, delta_months: i32) -> NaiveDate {
    let total = date.year() * 12 + (date.month() as i32 - 1) + delta_months;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    let max_d = days_in_month(y, m);
    NaiveDate::from_ymd_opt(y, m, date.day().min(max_d)).unwrap_or(date)
}

/// 将任意 `(start_date, recurrence, rule)` 格式化为统一的 Apple HIG 简洁重复摘要（零 `·` 中点）。
pub fn format_rule_summary(
    start_date: NaiveDate,
    recurrence: Recurrence,
    rule: Option<&RecurrenceRule>,
    lang: AppLang,
) -> String {
    if !recurrence.is_recurring() {
        return recurrence.label_for(lang).to_string();
    }
    let tmp = CalendarEvent {
        id: String::new(),
        title: String::new(),
        notes: String::new(),
        start_date,
        end_date: start_date,
        all_day: false,
        start_min: 0,
        end_min: 60,
        color: CalendarColor::Amber,
        recurrence,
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
        recurrence_rule: rule.cloned().and_then(RecurrenceRule::normalized),
        recurrence_parent_id: None,
        original_start_date: None,
    };
    format_recurrence_summary(&tmp, lang)
}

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
    pub recurrence_rule: Option<RecurrenceRule>,
    /// 若本草稿是从重复系列的某次发生打开，记录该发生日期（用于范围确认与 `plan_recurring_mutation`）
    pub occurrence_date: Option<NaiveDate>,
    /// 若本条为单次例外事件，指向所属重复主系列的 ID
    pub recurrence_parent_id: Option<String>,
    /// 若本条为单次例外事件，记录原本对应的重复发生日期
    pub original_start_date: Option<NaiveDate>,
    /// 编辑浮层中重复预设下拉菜单展开态
    pub rec_menu_open: bool,
    /// 编辑浮层中内联自定义重复规则面板展开态
    pub rec_custom_open: bool,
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
            recurrence_rule: None,
            occurrence_date: None,
            recurrence_parent_id: None,
            original_start_date: None,
            rec_menu_open: false,
            rec_custom_open: false,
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

    pub fn from_event_on(
        ev: &CalendarEvent,
        occ_date: Option<NaiveDate>,
        anchor: Option<Point<Pixels>>,
    ) -> Self {
        let span = (ev.end_date - ev.start_date).num_days().max(0);
        let (start_date, end_date) = match occ_date {
            Some(occ) if ev.recurrence.is_recurring() => (occ, occ + Duration::days(span)),
            _ => (ev.start_date, ev.end_date.max(ev.start_date)),
        };
        Self {
            id: Some(ev.id.clone()),
            start_date,
            end_date,
            all_day: ev.all_day,
            start_min: ev.start_min,
            end_min: ev.effective_end_min(),
            color: ev.color,
            recurrence: ev.recurrence,
            recurrence_rule: ev.recurrence_rule.clone(),
            occurrence_date: occ_date,
            recurrence_parent_id: ev.recurrence_parent_id.clone(),
            original_start_date: ev.original_start_date,
            rec_menu_open: false,
            rec_custom_open: false,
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

    pub fn is_recurring_exception(&self) -> bool {
        self.recurrence_parent_id
            .as_deref()
            .is_some_and(|s| !s.is_empty())
    }

    pub fn recurrence_summary(&self, lang: AppLang) -> String {
        format_rule_summary(
            self.start_date,
            self.recurrence,
            self.recurrence_rule.as_ref(),
            lang,
        )
    }

    pub fn active_recurrence_preset(&self) -> RecurrencePreset {
        if !self.recurrence.is_recurring() {
            return RecurrencePreset::None;
        }
        let rule = self.recurrence_rule.as_ref();
        let interval = rule.map_or(1, |r| r.interval.clamp(1, 99));
        let by_weekdays = rule.map_or(0, |r| r.by_weekdays & 0x7F);
        let monthly_mode = rule.map_or(MonthlyRuleMode::DayOfMonth, |r| r.monthly_mode);
        let end = rule.map_or(RecurrenceEnd::Never, |r| r.end);

        if !end.is_never() {
            return RecurrencePreset::Custom;
        }
        let orig_bit = 1u8 << self.start_date.weekday().num_days_from_monday();
        match (self.recurrence, interval, by_weekdays, monthly_mode) {
            (Recurrence::Daily, 1, _, _) => RecurrencePreset::Daily,
            (Recurrence::Weekdays, 1, _, _) => RecurrencePreset::Weekdays,
            (Recurrence::Weekly, 1, m, _) if m == 0 || m == orig_bit => RecurrencePreset::Weekly,
            (Recurrence::Weekly, 2, m, _) if m == 0 || m == orig_bit => RecurrencePreset::Biweekly,
            (Recurrence::Monthly, 1, _, MonthlyRuleMode::DayOfMonth) => RecurrencePreset::Monthly,
            (Recurrence::Yearly, 1, _, _) => RecurrencePreset::Yearly,
            _ => RecurrencePreset::Custom,
        }
    }

    pub fn apply_recurrence_preset(&mut self, preset: RecurrencePreset) {
        let existing_exdates = self
            .recurrence_rule
            .as_ref()
            .map(|r| r.exdates.clone())
            .unwrap_or_default();
        match preset {
            RecurrencePreset::None => {
                self.recurrence = Recurrence::None;
                self.recurrence_rule = None;
                self.rec_custom_open = false;
            }
            RecurrencePreset::Daily => {
                self.recurrence = Recurrence::Daily;
                self.recurrence_rule = RecurrenceRule {
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Weekdays => {
                self.recurrence = Recurrence::Weekdays;
                self.recurrence_rule = RecurrenceRule {
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Weekly => {
                self.recurrence = Recurrence::Weekly;
                self.recurrence_rule = RecurrenceRule {
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Biweekly => {
                self.recurrence = Recurrence::Weekly;
                self.recurrence_rule = RecurrenceRule {
                    interval: 2,
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Monthly => {
                self.recurrence = Recurrence::Monthly;
                self.recurrence_rule = RecurrenceRule {
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Yearly => {
                self.recurrence = Recurrence::Yearly;
                self.recurrence_rule = RecurrenceRule {
                    exdates: existing_exdates,
                    ..Default::default()
                }
                .normalized();
                self.rec_custom_open = false;
            }
            RecurrencePreset::Custom => {
                self.open_custom_recurrence();
            }
        }
        self.rec_menu_open = false;
    }

    pub fn open_custom_recurrence(&mut self) {
        self.rec_menu_open = false;
        self.rec_custom_open = true;
        match self.recurrence {
            Recurrence::None => {
                self.recurrence = Recurrence::Weekly;
                let mut rule = self.recurrence_rule.take().unwrap_or_default();
                rule.by_weekdays = 1u8 << self.start_date.weekday().num_days_from_monday();
                self.recurrence_rule = rule.normalized();
            }
            Recurrence::Weekdays => {
                self.recurrence = Recurrence::Weekly;
                let mut rule = self.recurrence_rule.take().unwrap_or_default();
                rule.by_weekdays = 0b001_1111; // Mon..Fri
                self.recurrence_rule = rule.normalized();
            }
            Recurrence::Weekly => {
                let mut rule = self.recurrence_rule.take().unwrap_or_default();
                if (rule.by_weekdays & 0x7F) == 0 {
                    rule.by_weekdays = 1u8 << self.start_date.weekday().num_days_from_monday();
                }
                self.recurrence_rule = rule.normalized();
            }
            _ => {}
        }
    }

    pub fn set_custom_frequency(&mut self, freq: Recurrence) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        self.recurrence = freq;
        match freq {
            Recurrence::Weekly => {
                if (rule.by_weekdays & 0x7F) == 0 {
                    rule.by_weekdays = 1u8 << self.start_date.weekday().num_days_from_monday();
                }
                rule.monthly_mode = MonthlyRuleMode::DayOfMonth;
            }
            Recurrence::Monthly => {
                rule.by_weekdays = 0;
            }
            _ => {
                rule.by_weekdays = 0;
                rule.monthly_mode = MonthlyRuleMode::DayOfMonth;
            }
        }
        self.recurrence_rule = rule.normalized();
    }

    pub fn adjust_custom_interval(&mut self, delta: i32) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        let next = (i32::from(rule.interval.clamp(1, 99)) + delta).clamp(1, 99) as u16;
        rule.interval = next;
        self.recurrence_rule = rule.normalized();
    }

    pub fn effective_weekly_mask(&self) -> u8 {
        let m = self
            .recurrence_rule
            .as_ref()
            .map_or(0, |r| r.by_weekdays & 0x7F);
        if m != 0 {
            m
        } else {
            1u8 << self.start_date.weekday().num_days_from_monday()
        }
    }

    pub fn toggle_custom_weekday(&mut self, wd_idx: u8) {
        if wd_idx > 6 {
            return;
        }
        let bit = 1u8 << wd_idx;
        let cur = self.effective_weekly_mask();
        let next = if (cur & bit) != 0 {
            let cleared = cur & !bit;
            if cleared == 0 { cur } else { cleared }
        } else {
            cur | bit
        };
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        rule.by_weekdays = next;
        self.recurrence_rule = rule.normalized();
    }

    pub fn default_monthly_nth_weekday(&self) -> (i8, u8) {
        let (nth, is_last) = weekday_occurrence_in_month(self.start_date);
        let wd = self.start_date.weekday().num_days_from_monday() as u8;
        let target_nth = if is_last { -1 } else { nth.clamp(1, 4) };
        (target_nth, wd)
    }

    pub fn set_custom_monthly_mode(&mut self, mode: MonthlyRuleMode) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        rule.monthly_mode = mode;
        self.recurrence_rule = rule.normalized();
    }

    pub fn set_custom_end_kind(&mut self, kind: u8) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        rule.end = match kind {
            0 => RecurrenceEnd::Never,
            1 => match rule.end {
                RecurrenceEnd::Until(u) if u >= self.start_date => RecurrenceEnd::Until(u),
                _ => RecurrenceEnd::Until(
                    shift_date_months(self.start_date, 3).max(self.start_date),
                ),
            },
            _ => match rule.end {
                RecurrenceEnd::Count(c) if c >= 2 => RecurrenceEnd::Count(c.clamp(2, 999)),
                _ => RecurrenceEnd::Count(5),
            },
        };
        self.recurrence_rule = rule.normalized();
    }

    pub fn shift_custom_until_days(&mut self, delta_days: i64) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        let cur = match rule.end {
            RecurrenceEnd::Until(u) => u,
            _ => shift_date_months(self.start_date, 3),
        };
        let next = (cur + Duration::days(delta_days)).max(self.start_date);
        rule.end = RecurrenceEnd::Until(next);
        self.recurrence_rule = rule.normalized();
    }

    pub fn shift_custom_until_months(&mut self, delta_months: i32) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        let cur = match rule.end {
            RecurrenceEnd::Until(u) => u,
            _ => shift_date_months(self.start_date, 3),
        };
        let next = shift_date_months(cur, delta_months).max(self.start_date);
        rule.end = RecurrenceEnd::Until(next);
        self.recurrence_rule = rule.normalized();
    }

    pub fn adjust_custom_count(&mut self, delta: i32) {
        let mut rule = self.recurrence_rule.take().unwrap_or_default();
        let cur = match rule.end {
            RecurrenceEnd::Count(c) => c as i32,
            _ => 5,
        };
        let next = (cur + delta).clamp(2, 999) as u32;
        rule.end = RecurrenceEnd::Count(next);
        self.recurrence_rule = rule.normalized();
    }

    pub fn shift_date(&mut self, delta_days: i64) {
        let span = (self.end_date - self.start_date).num_days().max(0);
        self.start_date += Duration::days(delta_days);
        self.end_date = self.start_date + Duration::days(span);
        if let Some(rule) = self.recurrence_rule.as_mut() {
            if let RecurrenceEnd::Until(u) = rule.end {
                if u < self.start_date {
                    rule.end = RecurrenceEnd::Until(self.start_date);
                }
            }
        }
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
        let recurrence_rule = if self.recurrence.is_recurring() {
            self.recurrence_rule.and_then(RecurrenceRule::normalized)
        } else {
            None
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
            recurrence_rule,
            recurrence_parent_id: self.recurrence_parent_id,
            original_start_date: self.original_start_date,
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
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let mut d = EventDraft::from_event_on(&ev, None, None);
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

    #[test]
    fn from_event_on_uses_occurrence_date_and_preserves_span() {
        let master_start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let master_end = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
        let occ = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let ev = CalendarEvent {
            id: "ev-rec".to_string(),
            title: "Sprint".to_string(),
            notes: String::new(),
            start_date: master_start,
            end_date: master_end,
            all_day: true,
            start_min: 0,
            end_min: 60,
            color: CalendarColor::Sky,
            recurrence: Recurrence::Monthly,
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
                interval: 2,
                ..Default::default()
            }),
            recurrence_parent_id: None,
            original_start_date: None,
        };

        let d = EventDraft::from_event_on(&ev, Some(occ), None);
        assert_eq!(d.start_date, occ);
        assert_eq!(d.end_date, NaiveDate::from_ymd_opt(2026, 6, 17).unwrap());
        assert_eq!(d.occurrence_date, Some(occ));
        assert_eq!(d.active_recurrence_preset(), RecurrencePreset::Custom);
        assert_eq!(d.recurrence_rule.as_ref().unwrap().interval, 2);
    }

    #[test]
    fn custom_rule_editing_and_normalization_work_cleanly() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(); // 4th & last Saturday
        let mut d = EventDraft::new_range(date, 540, 600, 1440, None);
        assert_eq!(d.active_recurrence_preset(), RecurrencePreset::None);

        d.apply_recurrence_preset(RecurrencePreset::Biweekly);
        assert_eq!(d.recurrence, Recurrence::Weekly);
        assert_eq!(d.active_recurrence_preset(), RecurrencePreset::Biweekly);
        assert_eq!(d.recurrence_rule.as_ref().unwrap().interval, 2);

        // Weekly multi-select keeps at least one weekday active
        d.open_custom_recurrence();
        let sat_bit = 5u8; // Saturday
        d.toggle_custom_weekday(sat_bit); // cannot unselect last active day
        assert_eq!(d.effective_weekly_mask(), 1u8 << sat_bit);
        d.toggle_custom_weekday(1); // Tuesday
        assert_eq!(d.effective_weekly_mask(), (1u8 << 1) | (1u8 << sat_bit));

        // End condition Until defaults to +3 months and clamps >= start_date
        d.set_custom_end_kind(1);
        assert_eq!(
            d.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Until(NaiveDate::from_ymd_opt(2027, 3, 26).unwrap())
        );
        d.shift_custom_until_months(-12);
        assert_eq!(
            d.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Until(date)
        );

        // End condition Count clamps 2..=999
        d.set_custom_end_kind(2);
        assert_eq!(
            d.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Count(5)
        );
        d.adjust_custom_count(-10);
        assert_eq!(
            d.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Count(2)
        );

        // Monthly NthWeekday helper on last Saturday yields (-1, 5)
        d.set_custom_frequency(Recurrence::Monthly);
        assert_eq!(d.default_monthly_nth_weekday(), (-1, 5));
        d.set_custom_monthly_mode(MonthlyRuleMode::NthWeekday {
            nth: -1,
            weekday: 5,
        });
        let zh_summary = d.recurrence_summary(AppLang::Zh);
        let ja_summary = d.recurrence_summary(AppLang::Ja);
        assert!(!zh_summary.contains(" · "));
        assert!(!ja_summary.contains(" · "));
        assert!(zh_summary.contains("最后一个周六"));
        assert!(ja_summary.contains("最終土曜"));

        // Resetting to None clears rule on into_event
        d.apply_recurrence_preset(RecurrencePreset::None);
        let ev = d.into_event("Clean".into(), String::new(), 1440);
        assert_eq!(ev.recurrence, Recurrence::None);
        assert!(ev.recurrence_rule.is_none());
    }
}
