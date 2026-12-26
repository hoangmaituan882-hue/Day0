//! Advanced recurrence evaluation, formatting, and series mutation planner (zero extra deps).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::backup::sha256_hex;
use crate::model::{AppLang, CalendarEvent, MonthlyRuleMode, Recurrence, RecurrenceEnd, RecurrenceRule};

const WEEKDAYS_MASK: u8 = 0b001_1111; // Mon..=Fri (bits 0..=4)
static EVENT_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

// ───────────────────────── Date Math Helpers ─────────────────────────

#[inline]
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in `(year, month)` (`month` in `1..=12`).
#[inline]
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Computes the `nth` (`1..=4` or `-1` for last) occurrence of `weekday` (`0 = Mon .. 6 = Sun`)
/// in `(year, month)`.
pub fn nth_weekday_in_month(year: i32, month: u32, nth: i8, weekday: u8) -> Option<NaiveDate> {
    if weekday > 6 || !(1..=12).contains(&month) {
        return None;
    }
    let dim = days_in_month(year, month);
    if nth == -1 {
        let last = NaiveDate::from_ymd_opt(year, month, dim)?;
        let last_wd = last.weekday().num_days_from_monday() as i32;
        let diff = (last_wd - i32::from(weekday)).rem_euclid(7) as u32;
        NaiveDate::from_ymd_opt(year, month, dim - diff)
    } else if (1..=4).contains(&nth) {
        let first = NaiveDate::from_ymd_opt(year, month, 1)?;
        let first_wd = first.weekday().num_days_from_monday() as i32;
        let offset = (i32::from(weekday) - first_wd).rem_euclid(7) as u32;
        let day = 1 + offset + ((nth as u32 - 1) * 7);
        if day <= dim {
            NaiveDate::from_ymd_opt(year, month, day)
        } else {
            None
        }
    } else {
        None
    }
}

/// Returns `(nth_in_month (1..=5), is_last_in_month)` for `date`, useful for UI labels such as
/// "每月第4个周六" / "每月最后一个周六".
pub fn weekday_occurrence_in_month(date: NaiveDate) -> (i8, bool) {
    let day = date.day();
    let nth = ((day - 1) / 7 + 1) as i8;
    let is_last = day + 7 > days_in_month(date.year(), date.month());
    (nth, is_last)
}

#[inline]
fn effective_rule_params(ev: &CalendarEvent) -> (u16, u8, MonthlyRuleMode, RecurrenceEnd, &[NaiveDate]) {
    if let Some(rule) = ev.recurrence_rule.as_ref() {
        let monthly_mode = match rule.monthly_mode {
            MonthlyRuleMode::DayOfMonth => MonthlyRuleMode::DayOfMonth,
            MonthlyRuleMode::NthWeekday { nth, weekday } => {
                let clean_nth = match nth {
                    1..=4 => nth,
                    n if n < 0 => -1,
                    _ => 4,
                };
                MonthlyRuleMode::NthWeekday {
                    nth: clean_nth,
                    weekday: weekday.min(6),
                }
            }
        };
        (
            rule.interval.clamp(1, 99),
            rule.by_weekdays & 0x7F,
            monthly_mode,
            rule.end,
            &rule.exdates,
        )
    } else {
        (1, 0, MonthlyRuleMode::DayOfMonth, RecurrenceEnd::Never, &[])
    }
}

#[inline]
fn monday_of_week(d: NaiveDate) -> NaiveDate {
    d - Duration::days(i64::from(d.weekday().num_days_from_monday()))
}

#[inline]
fn weekly_effective_mask(rec: Recurrence, origin: NaiveDate, by_weekdays: u8) -> u8 {
    match rec {
        Recurrence::Weekdays => WEEKDAYS_MASK,
        Recurrence::Weekly => {
            let masked = by_weekdays & 0x7F;
            if masked != 0 {
                masked
            } else {
                1u8 << origin.weekday().num_days_from_monday()
            }
        }
        _ => 0,
    }
}

fn rule_matches_day(
    rec: Recurrence,
    origin: NaiveDate,
    day: NaiveDate,
    interval: u16,
    by_weekdays: u8,
    monthly_mode: MonthlyRuleMode,
) -> bool {
    if day < origin {
        return false;
    }
    let step = i64::from(interval.clamp(1, 99));
    match rec {
        Recurrence::None => false,
        Recurrence::Daily => (day - origin).num_days() % step == 0,
        Recurrence::Weekdays | Recurrence::Weekly => {
            let mask = weekly_effective_mask(rec, origin, by_weekdays);
            let day_wd = day.weekday().num_days_from_monday();
            if (mask & (1u8 << day_wd)) == 0 {
                return false;
            }
            let weeks_diff = (monday_of_week(day) - monday_of_week(origin)).num_days() / 7;
            weeks_diff >= 0 && weeks_diff % step == 0
        }
        Recurrence::Monthly => {
            let months_diff =
                (day.year() - origin.year()) * 12 + (day.month() as i32 - origin.month() as i32);
            if months_diff < 0 || i64::from(months_diff) % step != 0 {
                return false;
            }
            match monthly_mode {
                MonthlyRuleMode::DayOfMonth => {
                    day.day() == origin.day().min(days_in_month(day.year(), day.month()))
                }
                MonthlyRuleMode::NthWeekday { nth, weekday } => {
                    nth_weekday_in_month(day.year(), day.month(), nth, weekday) == Some(day)
                }
            }
        }
        Recurrence::Yearly => {
            let years_diff = day.year() - origin.year();
            years_diff >= 0
                && i64::from(years_diff) % step == 0
                && day.month() == origin.month()
                && day.day() == origin.day().min(days_in_month(day.year(), day.month()))
        }
    }
}

/// Computes the exact 0-based sequence index of a matching occurrence `day >= origin`
/// BEFORE `exdates` subtraction (RFC 5545 semantics) in O(1) time.
/// Precondition: `day >= origin` and `rule_matches_day(...) == true`.
fn occurrence_index_before_exdates(
    rec: Recurrence,
    origin: NaiveDate,
    day: NaiveDate,
    interval: u16,
    by_weekdays: u8,
    monthly_mode: MonthlyRuleMode,
) -> u64 {
    let step = i64::from(interval.clamp(1, 99));
    match rec {
        Recurrence::None => 0,
        Recurrence::Daily => ((day - origin).num_days() / step) as u64,
        Recurrence::Weekdays | Recurrence::Weekly => {
            let mask = weekly_effective_mask(rec, origin, by_weekdays);
            let orig_wd = origin.weekday().num_days_from_monday();
            let day_wd = day.weekday().num_days_from_monday();
            let weeks_diff = (monday_of_week(day) - monday_of_week(origin)).num_days() / 7;
            let k = (weeks_diff / step) as u64;
            let orig_before_mask = (1u8 << orig_wd) - 1;
            let day_before_mask = (1u8 << day_wd) - 1;
            if k == 0 {
                u64::from((mask & (day_before_mask & !orig_before_mask)).count_ones())
            } else {
                let first_week = u64::from((mask & !orig_before_mask).count_ones());
                let full_weeks = (k - 1) * u64::from(mask.count_ones());
                let last_week = u64::from((mask & day_before_mask).count_ones());
                first_week + full_weeks + last_week
            }
        }
        Recurrence::Monthly => {
            let months_diff =
                (day.year() - origin.year()) * 12 + (day.month() as i32 - origin.month() as i32);
            let k = (i64::from(months_diff) / step) as u64;
            match monthly_mode {
                MonthlyRuleMode::DayOfMonth => k,
                MonthlyRuleMode::NthWeekday { nth, weekday } => {
                    let month0_hit =
                        nth_weekday_in_month(origin.year(), origin.month(), nth, weekday)
                            .is_some_and(|d0| d0 >= origin);
                    if month0_hit { k } else { k.saturating_sub(1) }
                }
            }
        }
        Recurrence::Yearly => ((day.year() - origin.year()) as i64 / step) as u64,
    }
}

/// Counts occurrences of `ev` strictly before `cutoff` (and `>= ev.start_date`), BEFORE `exdates`
/// subtraction, used when splitting a `Count(N)` series with `RecurringScope::Following`.
fn count_occurrences_strictly_before(ev: &CalendarEvent, cutoff: NaiveDate) -> u32 {
    if !ev.recurrence.is_recurring() || cutoff <= ev.start_date {
        return 0;
    }
    let origin = ev.start_date;
    let last_day = cutoff - Duration::days(1);
    let (interval, by_weekdays, monthly_mode, _, _) = effective_rule_params(ev);
    let step = i64::from(interval);

    let count_u64: u64 = match ev.recurrence {
        Recurrence::None => 0,
        Recurrence::Daily => ((last_day - origin).num_days() / step + 1) as u64,
        Recurrence::Weekdays | Recurrence::Weekly => {
            let mask = weekly_effective_mask(ev.recurrence, origin, by_weekdays);
            let orig_wd = origin.weekday().num_days_from_monday();
            let last_wd = last_day.weekday().num_days_from_monday();
            let orig_before_mask = (1u8 << orig_wd) - 1;
            let last_incl_mask = ((1u16 << (last_wd + 1)) - 1) as u8;
            let weeks_diff = (monday_of_week(last_day) - monday_of_week(origin)).num_days() / 7;
            let full_active_periods = (weeks_diff / step) as u64;
            let last_week_is_active = weeks_diff % step == 0;

            if full_active_periods == 0 {
                if last_week_is_active {
                    u64::from((mask & (last_incl_mask & !orig_before_mask)).count_ones())
                } else {
                    u64::from((mask & !orig_before_mask).count_ones())
                }
            } else {
                let first_week = u64::from((mask & !orig_before_mask).count_ones());
                let per_week = u64::from(mask.count_ones());
                if last_week_is_active {
                    first_week
                        + (full_active_periods - 1) * per_week
                        + u64::from((mask & last_incl_mask).count_ones())
                } else {
                    first_week + full_active_periods * per_week
                }
            }
        }
        Recurrence::Monthly => {
            let months_diff = (last_day.year() - origin.year()) * 12
                + (last_day.month() as i32 - origin.month() as i32);
            let k = (i64::from(months_diff) / step) as u64;
            let last_active_m_off = (k as i32) * (interval as i32);
            let total_m = origin.year() * 12 + (origin.month() as i32 - 1) + last_active_m_off;
            let ly = total_m.div_euclid(12);
            let lm = (total_m.rem_euclid(12) + 1) as u32;

            let cand_in_month = |y: i32, m: u32| -> Option<NaiveDate> {
                match monthly_mode {
                    MonthlyRuleMode::DayOfMonth => {
                        NaiveDate::from_ymd_opt(y, m, origin.day().min(days_in_month(y, m)))
                    }
                    MonthlyRuleMode::NthWeekday { nth, weekday } => {
                        nth_weekday_in_month(y, m, nth, weekday)
                    }
                }
            };

            let mut total = k + 1;
            if let MonthlyRuleMode::NthWeekday { nth, weekday } = monthly_mode
                && !nth_weekday_in_month(origin.year(), origin.month(), nth, weekday)
                    .is_some_and(|d0| d0 >= origin)
            {
                total = total.saturating_sub(1);
            }
            if let Some(last_cand) = cand_in_month(ly, lm)
                && last_cand > last_day
            {
                total = total.saturating_sub(1);
            }
            total
        }
        Recurrence::Yearly => {
            let years_diff = last_day.year() - origin.year();
            let k = (i64::from(years_diff) / step) as u64;
            let last_active_y = origin.year() + (k as i32) * (interval as i32);
            let last_cand = NaiveDate::from_ymd_opt(
                last_active_y,
                origin.month(),
                origin.day().min(days_in_month(last_active_y, origin.month())),
            );
            let mut total = k + 1;
            if last_cand.is_some_and(|d| d > last_day) {
                total = total.saturating_sub(1);
            }
            total
        }
    };

    count_u64.min(u64::from(u32::MAX)) as u32
}

/// Returns `true` if `ev` has at least one scheduled occurrence strictly before `cutoff`
/// (before `exdates` subtraction), or `false` if `cutoff` is on or before the first actual
/// occurrence of the series.
pub fn has_occurrences_before(ev: &CalendarEvent, cutoff: NaiveDate) -> bool {
    if !ev.recurrence.is_recurring() || cutoff <= ev.start_date {
        return false;
    }
    count_occurrences_strictly_before(ev, cutoff) > 0
}

// ───────────────────────── Public Evaluation API ─────────────────────────

/// Evaluates whether `ev` occurs on `day`, supporting all advanced recurrence rules,
/// smart end-of-month clamping, `Until` / `Count` end bounds, and `exdates`.
pub fn matches_occurrence(ev: &CalendarEvent, day: NaiveDate) -> bool {
    if !ev.recurrence.is_recurring() {
        return day >= ev.start_date && day <= ev.end_date.max(ev.start_date);
    }
    if day < ev.start_date {
        return false;
    }
    let (interval, by_weekdays, monthly_mode, end, exdates) = effective_rule_params(ev);

    if exdates.contains(&day) {
        return false;
    }
    if let RecurrenceEnd::Until(u) = end
        && day > u
    {
        return false;
    }
    if !rule_matches_day(
        ev.recurrence,
        ev.start_date,
        day,
        interval,
        by_weekdays,
        monthly_mode,
    ) {
        return false;
    }
    if let RecurrenceEnd::Count(limit) = end {
        if limit == 0 {
            return false;
        }
        let idx = occurrence_index_before_exdates(
            ev.recurrence,
            ev.start_date,
            day,
            interval,
            by_weekdays,
            monthly_mode,
        );
        if idx >= u64::from(limit) {
            return false;
        }
    }
    true
}

/// Fast date generator returning all occurrence dates of `ev` within `[start, end]` inclusive.
pub fn occurrence_dates_in_range(
    ev: &CalendarEvent,
    start: NaiveDate,
    end: NaiveDate,
) -> Vec<NaiveDate> {
    if end < start {
        return Vec::new();
    }
    if !ev.recurrence.is_recurring() {
        let s = start.max(ev.start_date);
        let e = end.min(ev.end_date.max(ev.start_date));
        if s > e {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = s;
        while cur <= e {
            out.push(cur);
            let Some(next) = cur.succ_opt() else {
                break;
            };
            cur = next;
        }
        return out;
    }

    let (interval, by_weekdays, monthly_mode, rec_end, exdates) = effective_rule_params(ev);
    let range_end = match rec_end {
        RecurrenceEnd::Until(u) => end.min(u),
        RecurrenceEnd::Count(0) => return Vec::new(),
        _ => end,
    };
    let range_start = start.max(ev.start_date);
    if range_start > range_end {
        return Vec::new();
    }

    let origin = ev.start_date;
    let step = i64::from(interval);
    let count_limit = match rec_end {
        RecurrenceEnd::Count(n) => Some(u64::from(n)),
        _ => None,
    };
    let mut out = Vec::new();

    match ev.recurrence {
        Recurrence::None => {}
        Recurrence::Daily => {
            let diff = (range_start - origin).num_days();
            let rem = diff % step;
            let first_off = if rem == 0 { 0 } else { step - rem };
            let Some(mut d) = range_start.checked_add_signed(Duration::days(first_off)) else {
                return out;
            };
            while d <= range_end {
                if let Some(limit) = count_limit {
                    let idx = ((d - origin).num_days() / step) as u64;
                    if idx >= limit {
                        break;
                    }
                }
                if !exdates.contains(&d) {
                    out.push(d);
                }
                let Some(next) = d.checked_add_signed(Duration::days(step)) else {
                    break;
                };
                d = next;
            }
        }
        Recurrence::Weekdays | Recurrence::Weekly => {
            let mask = weekly_effective_mask(ev.recurrence, origin, by_weekdays);
            let orig_mon = monday_of_week(origin);
            let start_mon = monday_of_week(range_start);
            let weeks_diff = (start_mon - orig_mon).num_days() / 7;
            let rem = weeks_diff % step;
            let week_adv = if rem == 0 { 0 } else { step - rem };
            let Some(mut cur_mon) = start_mon.checked_add_signed(Duration::days(week_adv * 7))
            else {
                return out;
            };
            'weeks: while cur_mon <= range_end {
                for wd in 0..7u8 {
                    if (mask & (1u8 << wd)) == 0 {
                        continue;
                    }
                    let Some(d) = cur_mon.checked_add_signed(Duration::days(i64::from(wd))) else {
                        break 'weeks;
                    };
                    if d < range_start {
                        continue;
                    }
                    if d > range_end {
                        break 'weeks;
                    }
                    if let Some(limit) = count_limit {
                        let idx = occurrence_index_before_exdates(
                            ev.recurrence,
                            origin,
                            d,
                            interval,
                            by_weekdays,
                            monthly_mode,
                        );
                        if idx >= limit {
                            break 'weeks;
                        }
                    }
                    if !exdates.contains(&d) {
                        out.push(d);
                    }
                }
                let Some(next_mon) = cur_mon.checked_add_signed(Duration::days(step * 7)) else {
                    break;
                };
                cur_mon = next_mon;
            }
        }
        Recurrence::Monthly => {
            let start_months = (range_start.year() - origin.year()) * 12
                + (range_start.month() as i32 - origin.month() as i32);
            let rem = i64::from(start_months) % step;
            let mut m_off = if rem == 0 {
                i64::from(start_months)
            } else {
                i64::from(start_months) + (step - rem)
            };
            let base_m = i64::from(origin.year()) * 12 + i64::from(origin.month() as i32 - 1);
            loop {
                let total_m = base_m + m_off;
                let y_i64 = total_m.div_euclid(12);
                if y_i64 > i64::from(range_end.year()) || y_i64 > 9999 {
                    break;
                }
                let y = y_i64 as i32;
                let m = (total_m.rem_euclid(12) + 1) as u32;
                if y == range_end.year() && m > range_end.month() {
                    break;
                }
                let cand = match monthly_mode {
                    MonthlyRuleMode::DayOfMonth => {
                        NaiveDate::from_ymd_opt(y, m, origin.day().min(days_in_month(y, m)))
                    }
                    MonthlyRuleMode::NthWeekday { nth, weekday } => {
                        nth_weekday_in_month(y, m, nth, weekday)
                    }
                };
                if let Some(d) = cand {
                    if d > range_end {
                        break;
                    }
                    if d >= range_start {
                        if let Some(limit) = count_limit {
                            let idx = occurrence_index_before_exdates(
                                ev.recurrence,
                                origin,
                                d,
                                interval,
                                by_weekdays,
                                monthly_mode,
                            );
                            if idx >= limit {
                                break;
                            }
                        }
                        if !exdates.contains(&d) {
                            out.push(d);
                        }
                    }
                }
                m_off += step;
            }
        }
        Recurrence::Yearly => {
            let start_years = range_start.year() - origin.year();
            let rem = i64::from(start_years) % step;
            let mut y_off = if rem == 0 {
                i64::from(start_years)
            } else {
                i64::from(start_years) + (step - rem)
            };
            loop {
                let y_i64 = i64::from(origin.year()) + y_off;
                if y_i64 > i64::from(range_end.year()) || y_i64 > 9999 {
                    break;
                }
                let y = y_i64 as i32;
                if let Some(d) = NaiveDate::from_ymd_opt(
                    y,
                    origin.month(),
                    origin.day().min(days_in_month(y, origin.month())),
                ) {
                    if d > range_end {
                        break;
                    }
                    if d >= range_start {
                        if let Some(limit) = count_limit {
                            let idx = ((y - origin.year()) as i64 / step) as u64;
                            if idx >= limit {
                                break;
                            }
                        }
                        if !exdates.contains(&d) {
                            out.push(d);
                        }
                    }
                }
                y_off += step;
            }
        }
    }

    out
}

// ───────────────────────── Minimal Apple-HIG Recurrence Summary ─────────────────────────

/// Formats a concise recurrence summary in Chinese or Japanese (strictly zero `' · '` middots).
pub fn format_recurrence_summary(ev: &CalendarEvent, lang: AppLang) -> String {
    if !ev.recurrence.is_recurring() {
        return ev.recurrence.label_for(lang).to_string();
    }
    let (interval, by_weekdays, monthly_mode, end, _) = effective_rule_params(ev);

    let mut base = match ev.recurrence {
        Recurrence::None => ev.recurrence.label_for(lang).to_string(),
        Recurrence::Daily => match (lang, interval) {
            (AppLang::Zh, 1) => "每天".to_string(),
            (AppLang::Zh, n) => format!("每 {n} 天"),
            (AppLang::Ja, 1) => "毎日".to_string(),
            (AppLang::Ja, n) => format!("{n}日ごと"),
        },
        Recurrence::Weekdays => match (lang, interval) {
            (AppLang::Zh, 1) => "工作日".to_string(),
            (AppLang::Zh, n) => format!("每 {n} 周 工作日"),
            (AppLang::Ja, 1) => "平日".to_string(),
            (AppLang::Ja, n) => format!("{n}週間ごと 平日"),
        },
        Recurrence::Weekly => {
            let orig_bit = 1u8 << ev.start_date.weekday().num_days_from_monday();
            let prefix = match (lang, interval) {
                (AppLang::Zh, 1) => "每周".to_string(),
                (AppLang::Zh, n) => format!("每 {n} 周"),
                (AppLang::Ja, 1) => "毎週".to_string(),
                (AppLang::Ja, n) => format!("{n}週間ごと"),
            };
            if by_weekdays != 0 && by_weekdays != orig_bit {
                let names: [&str; 7] = match lang {
                    AppLang::Zh => ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
                    AppLang::Ja => ["月", "火", "水", "木", "金", "土", "日"],
                };
                let days_str = (0..7u8)
                    .filter(|&i| (by_weekdays & (1u8 << i)) != 0)
                    .map(|i| names[i as usize])
                    .collect::<Vec<_>>()
                    .join("、");
                format!("{prefix} {days_str}")
            } else {
                prefix
            }
        }
        Recurrence::Monthly => {
            let prefix = match (lang, interval) {
                (AppLang::Zh, 1) => "每月".to_string(),
                (AppLang::Zh, n) => format!("每 {n} 个月"),
                (AppLang::Ja, 1) => "毎月".to_string(),
                (AppLang::Ja, n) => format!("{n}か月ごと"),
            };
            match monthly_mode {
                MonthlyRuleMode::DayOfMonth => prefix,
                MonthlyRuleMode::NthWeekday { nth, weekday } => {
                    let wd_idx = weekday.min(6) as usize;
                    match lang {
                        AppLang::Zh => {
                            let names = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
                            let ord = match nth {
                                -1 => "最后一个".to_string(),
                                n => format!("第{n}个"),
                            };
                            format!("{prefix}{ord}{}", names[wd_idx])
                        }
                        AppLang::Ja => {
                            let names = ["月曜", "火曜", "水曜", "木曜", "金曜", "土曜", "日曜"];
                            let ord = match nth {
                                -1 => "最終".to_string(),
                                n => format!("第{n}"),
                            };
                            format!("{prefix}{ord}{}", names[wd_idx])
                        }
                    }
                }
            }
        }
        Recurrence::Yearly => match (lang, interval) {
            (AppLang::Zh, 1) => "每年".to_string(),
            (AppLang::Zh, n) => format!("每 {n} 年"),
            (AppLang::Ja, 1) => "毎年".to_string(),
            (AppLang::Ja, n) => format!("{n}年ごと"),
        },
    };

    match end {
        RecurrenceEnd::Never => {}
        RecurrenceEnd::Until(u) => match lang {
            AppLang::Zh => base.push_str(&format!("，至 {}/{}/{}", u.year(), u.month(), u.day())),
            AppLang::Ja => base.push_str(&format!("、{}/{}/{}まで", u.year(), u.month(), u.day())),
        },
        RecurrenceEnd::Count(n) => match lang {
            AppLang::Zh => base.push_str(&format!("，共 {n} 次")),
            AppLang::Ja => base.push_str(&format!("、計{n}回")),
        },
    }

    base
}

// ───────────────────────── Pure Recurring Series Mutation Planner ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecurringScope {
    This,
    Following,
    All,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum RecurringMutationOp {
    Update { event: CalendarEvent },
    Delete,
    ResetException,
}

#[derive(Clone, Debug)]
pub struct RecurringMutationPlan {
    pub upserts: Vec<CalendarEvent>,
    pub delete_ids: Vec<String>,
    pub undo_before: Vec<CalendarEvent>,
    pub undo_after: Vec<CalendarEvent>,
    pub primary_event_id: Option<String>,
}

fn generate_event_id(all_events: &[CalendarEvent]) -> String {
    loop {
        let seq = EVENT_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let mut h = RandomState::new().build_hasher();
        h.write_u64(seq);
        h.write_u128(nanos);
        h.write_u32(pid);
        let rnd = h.finish();
        let seed = format!("{seq}:{nanos}:{pid}:{rnd}");
        let hex = sha256_hex(seed.as_bytes());
        let id = format!("ev-{}", &hex[..32]);
        if !all_events.iter().any(|e| e.id == id) {
            return id;
        }
    }
}

fn add_exdate(ev: &mut CalendarEvent, date: NaiveDate) {
    let mut rule = ev.recurrence_rule.take().unwrap_or_default();
    rule.exdates.push(date);
    ev.recurrence_rule = rule.normalized();
}

fn remove_exdate(ev: &mut CalendarEvent, date: NaiveDate) {
    if let Some(mut rule) = ev.recurrence_rule.take() {
        rule.exdates.retain(|&d| d != date);
        ev.recurrence_rule = rule.normalized();
    }
}

fn plan_update_all(
    all_events: &[CalendarEvent],
    master: &CalendarEvent,
    occurrence_date: NaiveDate,
    updated: CalendarEvent,
) -> RecurringMutationPlan {
    let delta_days = (updated.start_date - occurrence_date).num_days();
    let updated_span_days = (updated.end_date - updated.start_date).num_days().max(0);

    let mut new_master = updated;
    new_master.id = master.id.clone();
    new_master.recurrence_parent_id = None;
    new_master.original_start_date = None;
    let shifted_start = master
        .start_date
        .checked_add_signed(Duration::days(delta_days))
        .unwrap_or(master.start_date);
    let effective_delta = (shifted_start - master.start_date).num_days();
    new_master.start_date = shifted_start;
    new_master.end_date = new_master
        .start_date
        .checked_add_signed(Duration::days(updated_span_days))
        .unwrap_or(new_master.start_date);

    if !new_master.recurrence.is_recurring() {
        new_master.recurrence_rule = None;
    } else {
        let master_end = master
            .recurrence_rule
            .as_ref()
            .map_or(RecurrenceEnd::Never, |r| r.end);
        let mut rule = new_master.recurrence_rule.take().unwrap_or_default();
        if rule.exdates.is_empty()
            && let Some(orig_rule) = master.recurrence_rule.as_ref()
            && !orig_rule.exdates.is_empty()
        {
            rule.exdates = orig_rule.exdates.clone();
        }
        if effective_delta != 0 {
            for d in &mut rule.exdates {
                if let Some(shifted) = d.checked_add_signed(Duration::days(effective_delta)) {
                    *d = shifted;
                }
            }
            if let RecurrenceEnd::Until(u) = rule.end
                && rule.end == master_end
                && let Some(shifted_u) = u.checked_add_signed(Duration::days(effective_delta))
            {
                rule.end = RecurrenceEnd::Until(shifted_u);
            }
        }
        new_master.recurrence_rule = rule.normalized();
    }

    let mut upserts = vec![new_master.clone()];
    let mut undo_before = vec![master.clone()];
    let mut undo_after = vec![new_master.clone()];

    // Preserve existing standalone child exceptions when still recurring (shifting only
    // `original_start_date` when `effective_delta != 0` so it stays aligned with the master's
    // shifted `exdates`), and detach them cleanly when the master becomes non-recurring.
    if !new_master.recurrence.is_recurring() {
        for child in all_events
            .iter()
            .filter(|e| e.recurrence_parent_id.as_deref() == Some(master.id.as_str()))
        {
            undo_before.push(child.clone());
            let mut detached = child.clone();
            detached.recurrence_parent_id = None;
            detached.original_start_date = None;
            upserts.push(detached.clone());
            undo_after.push(detached);
        }
    } else if effective_delta != 0 {
        for child in all_events
            .iter()
            .filter(|e| e.recurrence_parent_id.as_deref() == Some(master.id.as_str()))
        {
            if let Some(orig_d) = child.original_start_date
                && let Some(shifted_orig) =
                    orig_d.checked_add_signed(Duration::days(effective_delta))
            {
                undo_before.push(child.clone());
                let mut shifted_child = child.clone();
                shifted_child.original_start_date = Some(shifted_orig);
                upserts.push(shifted_child.clone());
                undo_after.push(shifted_child);
            }
        }
    }

    RecurringMutationPlan {
        upserts,
        delete_ids: Vec::new(),
        undo_before,
        undo_after,
        primary_event_id: Some(master.id.clone()),
    }
}

fn plan_delete_all(all_events: &[CalendarEvent], master: &CalendarEvent) -> RecurringMutationPlan {
    let mut delete_ids = vec![master.id.clone()];
    let mut undo_before = vec![master.clone()];
    for child in all_events
        .iter()
        .filter(|e| e.recurrence_parent_id.as_deref() == Some(master.id.as_str()))
    {
        delete_ids.push(child.id.clone());
        undo_before.push(child.clone());
    }
    RecurringMutationPlan {
        upserts: Vec::new(),
        delete_ids,
        undo_before,
        undo_after: Vec::new(),
        primary_event_id: None,
    }
}

/// Plans atomic recurring-series mutations across all 7 operation/scope combinations:
/// - `Update` + `This` / `Following` / `All`
/// - `Delete` + `This` / `Following` / `All`
/// - `ResetException`
pub fn plan_recurring_mutation(
    all_events: &[CalendarEvent],
    target_id: &str,
    occurrence_date: NaiveDate,
    scope: RecurringScope,
    op: RecurringMutationOp,
) -> Result<RecurringMutationPlan, String> {
    let target = all_events
        .iter()
        .find(|e| e.id == target_id)
        .ok_or_else(|| format!("event not found: {target_id}"))?;

    if matches!(op, RecurringMutationOp::ResetException) {
        let parent_id = target
            .recurrence_parent_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("event {target_id} is not a recurring exception"))?;
        let orig_date = target
            .original_start_date
            .ok_or_else(|| format!("exception {target_id} is missing original_start_date"))?;
        let parent = all_events
            .iter()
            .find(|e| e.id == parent_id)
            .ok_or_else(|| format!("parent recurring event not found: {parent_id}"))?;

        let mut updated_parent = parent.clone();
        remove_exdate(&mut updated_parent, orig_date);

        return Ok(RecurringMutationPlan {
            upserts: vec![updated_parent.clone()],
            delete_ids: vec![target.id.clone()],
            undo_before: vec![parent.clone(), target.clone()],
            undo_after: vec![updated_parent],
            primary_event_id: Some(parent.id.clone()),
        });
    }

    // Non-recurring fallback: apply directly to the target event.
    if !target.recurrence.is_recurring() {
        return match op {
            RecurringMutationOp::Delete => Ok(RecurringMutationPlan {
                upserts: Vec::new(),
                delete_ids: vec![target.id.clone()],
                undo_before: vec![target.clone()],
                undo_after: Vec::new(),
                primary_event_id: None,
            }),
            RecurringMutationOp::Update { mut event } => {
                event.id = target.id.clone();
                event.end_date = event.end_date.max(event.start_date);
                event.recurrence_rule = if event.recurrence.is_recurring() {
                    event.recurrence_rule.and_then(RecurrenceRule::normalized)
                } else {
                    None
                };
                Ok(RecurringMutationPlan {
                    upserts: vec![event.clone()],
                    delete_ids: Vec::new(),
                    undo_before: vec![target.clone()],
                    undo_after: vec![event],
                    primary_event_id: Some(target.id.clone()),
                })
            }
            RecurringMutationOp::ResetException => unreachable!(),
        };
    }

    match (op, scope) {
        (RecurringMutationOp::Update { event: updated }, RecurringScope::This) => {
            let mut updated_master = target.clone();
            add_exdate(&mut updated_master, occurrence_date);

            let new_id = generate_event_id(all_events);
            let mut exception = updated;
            exception.id = new_id.clone();
            exception.end_date = exception.end_date.max(exception.start_date);
            exception.recurrence = Recurrence::None;
            exception.recurrence_rule = None;
            exception.recurrence_parent_id = Some(target.id.clone());
            exception.original_start_date = Some(occurrence_date);
            exception.external_source = None;
            exception.external_id = None;

            Ok(RecurringMutationPlan {
                upserts: vec![updated_master.clone(), exception.clone()],
                delete_ids: Vec::new(),
                undo_before: vec![target.clone()],
                undo_after: vec![updated_master, exception],
                primary_event_id: Some(new_id),
            })
        }

        (RecurringMutationOp::Update { event: updated }, RecurringScope::Following) => {
            if !has_occurrences_before(target, occurrence_date) {
                return Ok(plan_update_all(all_events, target, occurrence_date, updated));
            }

            let prior_count = count_occurrences_strictly_before(target, occurrence_date);
            let old_count_opt = target.recurrence_rule.as_ref().and_then(|r| match r.end {
                RecurrenceEnd::Count(c) => Some(c),
                _ => None,
            });

            // Truncate old master to end the day before `occurrence_date`.
            let prev_day = occurrence_date
                .checked_sub_signed(Duration::days(1))
                .unwrap_or(occurrence_date);
            let mut truncated_master = target.clone();
            let mut old_rule = truncated_master.recurrence_rule.take().unwrap_or_default();
            old_rule.end = RecurrenceEnd::Until(prev_day);
            old_rule.exdates.retain(|&d| d < occurrence_date);
            truncated_master.recurrence_rule = old_rule.normalized();

            // Build new master starting from the caller's updated occurrence date.
            let new_id = generate_event_id(all_events);
            let mut new_master = updated;
            new_master.id = new_id.clone();
            new_master.recurrence_parent_id = None;
            new_master.original_start_date = None;
            new_master.external_source = None;
            new_master.external_id = None;
            new_master.end_date = new_master.end_date.max(new_master.start_date);

            if !new_master.recurrence.is_recurring() {
                new_master.recurrence_rule = None;
            } else {
                let mut new_rule = new_master.recurrence_rule.take().unwrap_or_default();
                if new_rule.exdates.is_empty()
                    && let Some(orig_rule) = target.recurrence_rule.as_ref()
                {
                    new_rule.exdates = orig_rule
                        .exdates
                        .iter()
                        .copied()
                        .filter(|&d| d >= new_master.start_date)
                        .collect();
                } else {
                    new_rule.exdates.retain(|&d| d >= new_master.start_date);
                }
                if let (Some(old_c), RecurrenceEnd::Count(upd_c)) = (old_count_opt, new_rule.end)
                    && old_c == upd_c
                {
                    new_rule.end = RecurrenceEnd::Count(old_c.saturating_sub(prior_count).max(1));
                }
                new_master.recurrence_rule = new_rule.normalized();
            }

            // Re-parent existing child exceptions with original_start_date >= occurrence_date.
            let mut reparented_children: Vec<CalendarEvent> = Vec::new();
            let mut undo_before = vec![target.clone()];
            for child in all_events.iter().filter(|e| {
                e.recurrence_parent_id.as_deref() == Some(target.id.as_str())
                    && e.original_start_date.is_some_and(|d| d >= occurrence_date)
            }) {
                undo_before.push(child.clone());
                let mut moved_child = child.clone();
                if new_master.recurrence.is_recurring() {
                    moved_child.recurrence_parent_id = Some(new_id.clone());
                    if let Some(orig_d) = moved_child.original_start_date
                        && matches_occurrence(&new_master, orig_d)
                    {
                        add_exdate(&mut new_master, orig_d);
                    }
                } else {
                    moved_child.recurrence_parent_id = None;
                    moved_child.original_start_date = None;
                }
                reparented_children.push(moved_child);
            }

            let mut upserts = Vec::with_capacity(2 + reparented_children.len());
            upserts.push(truncated_master.clone());
            upserts.push(new_master.clone());
            upserts.extend(reparented_children.clone());

            let mut undo_after = Vec::with_capacity(upserts.len());
            undo_after.push(truncated_master);
            undo_after.push(new_master);
            undo_after.extend(reparented_children);

            Ok(RecurringMutationPlan {
                upserts,
                delete_ids: Vec::new(),
                undo_before,
                undo_after,
                primary_event_id: Some(new_id),
            })
        }

        (RecurringMutationOp::Update { event: updated }, RecurringScope::All) => {
            Ok(plan_update_all(all_events, target, occurrence_date, updated))
        }

        (RecurringMutationOp::Delete, RecurringScope::This) => {
            let mut updated_master = target.clone();
            add_exdate(&mut updated_master, occurrence_date);
            Ok(RecurringMutationPlan {
                upserts: vec![updated_master.clone()],
                delete_ids: Vec::new(),
                undo_before: vec![target.clone()],
                undo_after: vec![updated_master],
                primary_event_id: Some(target.id.clone()),
            })
        }

        (RecurringMutationOp::Delete, RecurringScope::Following) => {
            if !has_occurrences_before(target, occurrence_date) {
                return Ok(plan_delete_all(all_events, target));
            }
            let prev_day = occurrence_date
                .checked_sub_signed(Duration::days(1))
                .unwrap_or(occurrence_date);
            let mut truncated_master = target.clone();
            let mut old_rule = truncated_master.recurrence_rule.take().unwrap_or_default();
            old_rule.end = RecurrenceEnd::Until(prev_day);
            old_rule.exdates.retain(|&d| d < occurrence_date);
            truncated_master.recurrence_rule = old_rule.normalized();

            let mut delete_ids = Vec::new();
            let mut undo_before = vec![target.clone()];
            for child in all_events.iter().filter(|e| {
                e.recurrence_parent_id.as_deref() == Some(target.id.as_str())
                    && e.original_start_date.is_some_and(|d| d >= occurrence_date)
            }) {
                delete_ids.push(child.id.clone());
                undo_before.push(child.clone());
            }

            Ok(RecurringMutationPlan {
                upserts: vec![truncated_master.clone()],
                delete_ids,
                undo_before,
                undo_after: vec![truncated_master],
                primary_event_id: Some(target.id.clone()),
            })
        }

        (RecurringMutationOp::Delete, RecurringScope::All) => Ok(plan_delete_all(all_events, target)),

        (RecurringMutationOp::ResetException, _) => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CalendarColor, PrepKind};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn mk_rec(
        id: &str,
        start: NaiveDate,
        rec: Recurrence,
        rule: Option<RecurrenceRule>,
    ) -> CalendarEvent {
        CalendarEvent {
            id: id.to_string(),
            title: id.to_string(),
            notes: String::new(),
            start_date: start,
            end_date: start,
            all_day: false,
            start_min: 9 * 60,
            end_min: 10 * 60,
            color: CalendarColor::Sky,
            recurrence: rec,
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
            recurrence_rule: rule.and_then(RecurrenceRule::normalized),
            recurrence_parent_id: None,
            original_start_date: None,
        }
    }

    fn scan_matches(ev: &CalendarEvent, start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
        let mut out = Vec::new();
        let mut cur = start;
        while cur <= end {
            if matches_occurrence(ev, cur) {
                out.push(cur);
            }
            cur += Duration::days(1);
        }
        out
    }

    #[test]
    fn smart_end_of_month_and_leap_year_clamping() {
        // Monthly on the 31st: Jan 31 -> Feb 28 (2026) / Feb 29 (2028), Apr 30, May 31
        let m31 = mk_rec("m31", d(2026, 1, 31), Recurrence::Monthly, None);
        assert!(m31.matches_occurrence(d(2026, 1, 31)));
        assert!(m31.matches_occurrence(d(2026, 2, 28)));
        assert!(!m31.matches_occurrence(d(2026, 2, 27)));
        assert!(m31.matches_occurrence(d(2026, 3, 31)));
        assert!(m31.matches_occurrence(d(2026, 4, 30)));
        assert!(m31.matches_occurrence(d(2028, 2, 29)));
        assert!(!m31.matches_occurrence(d(2028, 2, 28)));
        assert!(Recurrence::Monthly.matches_day(d(2026, 1, 31), d(2026, 2, 28)));

        // Yearly on Feb 29 -> clamps to Feb 28 in non-leap years, returns to Feb 29 in leap years
        let leap = mk_rec("leap", d(2024, 2, 29), Recurrence::Yearly, None);
        assert!(leap.matches_occurrence(d(2024, 2, 29)));
        assert!(leap.matches_occurrence(d(2025, 2, 28)));
        assert!(leap.matches_occurrence(d(2026, 2, 28)));
        assert!(leap.matches_occurrence(d(2028, 2, 29)));
        assert!(!leap.matches_occurrence(d(2028, 2, 28)));
        assert!(Recurrence::Yearly.matches_day(d(2024, 2, 29), d(2025, 2, 28)));
    }

    #[test]
    fn nth_weekday_and_weekday_occurrence_helpers() {
        // 2026-12: 1st is Tuesday, 26th is 4th & last Saturday, 31st is 5th & last Thursday
        assert_eq!(nth_weekday_in_month(2026, 12, 1, 1), Some(d(2026, 12, 1)));
        assert_eq!(nth_weekday_in_month(2026, 12, 4, 5), Some(d(2026, 12, 26)));
        assert_eq!(nth_weekday_in_month(2026, 12, -1, 5), Some(d(2026, 12, 26)));
        assert_eq!(nth_weekday_in_month(2026, 12, -1, 3), Some(d(2026, 12, 31)));
        assert_eq!(weekday_occurrence_in_month(d(2026, 12, 26)), (4, true));
        assert_eq!(weekday_occurrence_in_month(d(2026, 12, 19)), (3, false));
        assert_eq!(weekday_occurrence_in_month(d(2026, 12, 31)), (5, true));
    }

    #[test]
    fn range_generator_matches_day_by_day_evaluator_across_all_rules() {
        let cases = vec![
            mk_rec(
                "daily-3-cnt",
                d(2026, 1, 1),
                Recurrence::Daily,
                Some(RecurrenceRule {
                    interval: 3,
                    end: RecurrenceEnd::Count(6),
                    exdates: vec![d(2026, 1, 4)],
                    ..Default::default()
                }),
            ),
            mk_rec(
                "weekdays-biweekly",
                d(2026, 1, 3), // Saturday origin
                Recurrence::Weekdays,
                Some(RecurrenceRule {
                    interval: 2,
                    end: RecurrenceEnd::Count(7),
                    exdates: vec![d(2026, 1, 14)],
                    ..Default::default()
                }),
            ),
            mk_rec(
                "weekly-tu-th-i2",
                d(2026, 1, 7), // Wednesday origin -> Thu Jan 8 is idx 0, then 2 weeks later Tue/Thu
                Recurrence::Weekly,
                Some(RecurrenceRule {
                    interval: 2,
                    by_weekdays: (1 << 1) | (1 << 3),
                    end: RecurrenceEnd::Count(5),
                    exdates: vec![d(2026, 1, 20)],
                    ..Default::default()
                }),
            ),
            mk_rec(
                "monthly-nth-late-origin",
                d(2026, 1, 20), // After 1st Monday of Jan -> Feb 2 is idx 0!
                Recurrence::Monthly,
                Some(RecurrenceRule {
                    interval: 1,
                    monthly_mode: MonthlyRuleMode::NthWeekday { nth: 1, weekday: 0 },
                    end: RecurrenceEnd::Count(3),
                    ..Default::default()
                }),
            ),
            mk_rec(
                "monthly-last-fri-i2",
                d(2026, 1, 1),
                Recurrence::Monthly,
                Some(RecurrenceRule {
                    interval: 2,
                    monthly_mode: MonthlyRuleMode::NthWeekday {
                        nth: -1,
                        weekday: 4,
                    },
                    end: RecurrenceEnd::Until(d(2026, 9, 30)),
                    ..Default::default()
                }),
            ),
            mk_rec(
                "yearly-leap-i2",
                d(2024, 2, 29),
                Recurrence::Yearly,
                Some(RecurrenceRule {
                    interval: 2,
                    end: RecurrenceEnd::Count(3),
                    ..Default::default()
                }),
            ),
        ];

        for ev in &cases {
            let start = d(2024, 1, 1);
            let end = d(2029, 12, 31);
            let fast = occurrence_dates_in_range(ev, start, end);
            let slow = scan_matches(ev, start, end);
            assert_eq!(fast, slow, "range vs match mismatch for {}", ev.id);
        }

        // Verify exact RFC 5545 Count semantics (exdate consumes a count slot!)
        let daily = &cases[0]; // Jan 1, [Jan 4 exdate], Jan 7, Jan 10, Jan 13, Jan 16
        assert_eq!(
            occurrence_dates_in_range(daily, d(2026, 1, 1), d(2026, 2, 1)),
            vec![
                d(2026, 1, 1),
                d(2026, 1, 7),
                d(2026, 1, 10),
                d(2026, 1, 13),
                d(2026, 1, 16),
            ]
        );
        // Verify late-origin Monthly NthWeekday Count(3) yields Feb, Mar, Apr
        let nth_late = &cases[3];
        assert_eq!(
            occurrence_dates_in_range(nth_late, d(2026, 1, 1), d(2026, 12, 31)),
            vec![d(2026, 2, 2), d(2026, 3, 2), d(2026, 4, 6)]
        );
    }

    #[test]
    fn recurrence_summary_has_zero_middots_and_clean_zh_ja_copy() {
        let ev1 = mk_rec(
            "e1",
            d(2026, 12, 1),
            Recurrence::Weekly,
            Some(RecurrenceRule {
                interval: 2,
                by_weekdays: (1 << 1) | (1 << 3),
                end: RecurrenceEnd::Count(6),
                ..Default::default()
            }),
        );
        let zh1 = ev1.recurrence_summary(AppLang::Zh);
        let ja1 = ev1.recurrence_summary(AppLang::Ja);
        assert_eq!(zh1, "每 2 周 周二、周四，共 6 次");
        assert_eq!(ja1, "2週間ごと 火、木、計6回");
        assert!(!zh1.contains(" · ") && !ja1.contains(" · "));

        let ev2 = mk_rec(
            "e2",
            d(2026, 12, 25),
            Recurrence::Monthly,
            Some(RecurrenceRule {
                monthly_mode: MonthlyRuleMode::NthWeekday {
                    nth: -1,
                    weekday: 4,
                },
                end: RecurrenceEnd::Until(d(2027, 6, 30)),
                ..Default::default()
            }),
        );
        assert_eq!(
            ev2.recurrence_summary(AppLang::Zh),
            "每月最后一个周五，至 2027/6/30"
        );
        assert_eq!(
            ev2.recurrence_summary(AppLang::Ja),
            "毎月最終金曜、2027/6/30まで"
        );
    }

    #[test]
    fn mutation_planner_handles_all_seven_operations_and_preserves_exceptions() {
        let master = mk_rec(
            "m1",
            d(2026, 12, 1),
            Recurrence::Daily,
            Some(RecurrenceRule {
                end: RecurrenceEnd::Count(5),
                ..Default::default()
            }),
        );

        // 1. Update + This (Dec 2)
        let mut edit_this = master.clone();
        edit_this.title = "Custom Dec 2".into();
        edit_this.start_date = d(2026, 12, 2);
        edit_this.end_date = d(2026, 12, 2);
        let p_this = plan_recurring_mutation(
            std::slice::from_ref(&master),
            "m1",
            d(2026, 12, 2),
            RecurringScope::This,
            RecurringMutationOp::Update { event: edit_this },
        )
        .unwrap();
        assert_eq!(p_this.upserts.len(), 2);
        let m_after_this = p_this.upserts.iter().find(|e| e.id == "m1").unwrap();
        let ex_dec2 = p_this.upserts.iter().find(|e| e.id != "m1").unwrap();
        assert!(!m_after_this.matches_occurrence(d(2026, 12, 2)));
        assert!(ex_dec2.is_recurring_exception());
        assert_eq!(ex_dec2.recurrence_parent_id.as_deref(), Some("m1"));
        assert_eq!(ex_dec2.original_start_date, Some(d(2026, 12, 2)));

        // Add another exception on Dec 4 so we can test Following re-parenting & All preservation
        let mut state = vec![m_after_this.clone(), ex_dec2.clone()];
        let mut edit_dec4 = m_after_this.clone();
        edit_dec4.title = "Custom Dec 4".into();
        edit_dec4.start_date = d(2026, 12, 4);
        edit_dec4.end_date = d(2026, 12, 4);
        let p_dec4 = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 4),
            RecurringScope::This,
            RecurringMutationOp::Update { event: edit_dec4 },
        )
        .unwrap();
        let m_with_two_ex = p_dec4.upserts.iter().find(|e| e.id == "m1").unwrap().clone();
        let ex_dec4 = p_dec4.upserts.iter().find(|e| e.id != "m1").unwrap().clone();
        state = vec![m_with_two_ex.clone(), ex_dec2.clone(), ex_dec4.clone()];

        // 2. Update + All preserves BOTH existing standalone exceptions untouched!
        let mut edit_all = m_with_two_ex.clone();
        edit_all.title = "Renamed Master".into();
        edit_all.start_date = d(2026, 12, 3); // same as occurrence_date -> delta 0
        edit_all.end_date = d(2026, 12, 3);
        let p_all = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 3),
            RecurringScope::All,
            RecurringMutationOp::Update { event: edit_all },
        )
        .unwrap();
        assert_eq!(p_all.upserts.len(), 1);
        assert!(p_all.delete_ids.is_empty());
        assert_eq!(p_all.upserts[0].start_date, d(2026, 12, 1));
        assert_eq!(p_all.upserts[0].title, "Renamed Master");

        // 3. Update + Following (Dec 3) splits Count(5) -> old Until(Dec 2) + new Count(3) & re-parents Dec 4 exception!
        let mut edit_fol = m_with_two_ex.clone();
        edit_fol.title = "Second Half".into();
        edit_fol.start_date = d(2026, 12, 3);
        edit_fol.end_date = d(2026, 12, 3);
        let p_fol = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 3),
            RecurringScope::Following,
            RecurringMutationOp::Update { event: edit_fol },
        )
        .unwrap();
        assert_eq!(p_fol.upserts.len(), 3); // truncated m1, new master, re-parented ex_dec4
        let old_m = p_fol.upserts.iter().find(|e| e.id == "m1").unwrap();
        let new_id = p_fol.primary_event_id.as_deref().unwrap();
        let new_m = p_fol.upserts.iter().find(|e| e.id == new_id).unwrap();
        let moved_ex4 = p_fol.upserts.iter().find(|e| e.id == ex_dec4.id).unwrap();
        assert_eq!(
            old_m.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Until(d(2026, 12, 2))
        );
        assert_eq!(
            new_m.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Count(3)
        );
        assert!(!new_m.matches_occurrence(d(2026, 12, 4)));
        assert!(new_m.matches_occurrence(d(2026, 12, 5)));
        assert!(!new_m.matches_occurrence(d(2026, 12, 6)));
        assert_eq!(moved_ex4.recurrence_parent_id.as_deref(), Some(new_id));

        // 4. Delete + This
        let p_del_this = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 3),
            RecurringScope::This,
            RecurringMutationOp::Delete,
        )
        .unwrap();
        assert!(!p_del_this.upserts[0].matches_occurrence(d(2026, 12, 3)));

        // 5. Delete + Following (Dec 3) truncates master and deletes Dec 4 exception, keeping Dec 2 exception
        let p_del_fol = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 3),
            RecurringScope::Following,
            RecurringMutationOp::Delete,
        )
        .unwrap();
        assert_eq!(p_del_fol.delete_ids, vec![ex_dec4.id.clone()]);
        assert_eq!(
            p_del_fol.upserts[0].recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Until(d(2026, 12, 2))
        );

        // 6. Delete + All deletes master + ALL child exceptions
        let p_del_all = plan_recurring_mutation(
            &state,
            "m1",
            d(2026, 12, 3),
            RecurringScope::All,
            RecurringMutationOp::Delete,
        )
        .unwrap();
        assert_eq!(p_del_all.delete_ids.len(), 3);
        assert!(p_del_all.upserts.is_empty());

        // 7. ResetException deletes exception & removes exdate from parent
        let p_reset = plan_recurring_mutation(
            &state,
            &ex_dec2.id,
            d(2026, 12, 2),
            RecurringScope::This,
            RecurringMutationOp::ResetException,
        )
        .unwrap();
        assert_eq!(p_reset.delete_ids, vec![ex_dec2.id.clone()]);
        assert!(p_reset.upserts[0].matches_occurrence(d(2026, 12, 2)));
    }

    #[test]
    fn plan_update_all_shifts_child_original_start_date_and_reset_restores_slot() {
        let master = mk_rec(
            "m-shift",
            d(2026, 12, 1),
            Recurrence::Daily,
            Some(RecurrenceRule {
                end: RecurrenceEnd::Until(d(2026, 12, 10)),
                ..Default::default()
            }),
        );

        // Create exception on Dec 2
        let mut ex_edit = master.clone();
        ex_edit.title = "Custom Dec 2".into();
        ex_edit.start_date = d(2026, 12, 2);
        ex_edit.end_date = d(2026, 12, 2);
        ex_edit.start_min = 14 * 60;
        ex_edit.end_min = 15 * 60;
        let p_this = plan_recurring_mutation(
            std::slice::from_ref(&master),
            "m-shift",
            d(2026, 12, 2),
            RecurringScope::This,
            RecurringMutationOp::Update { event: ex_edit },
        )
        .unwrap();
        let m1 = p_this.upserts.iter().find(|e| e.id == "m-shift").unwrap().clone();
        let ex1 = p_this.upserts.iter().find(|e| e.id != "m-shift").unwrap().clone();
        let state = vec![m1.clone(), ex1.clone()];

        // Shift entire series forward by +2 days (editing Dec 3 -> Dec 5 with Scope::All)
        let mut all_shift = m1.clone();
        all_shift.title = "Shifted Series".into();
        all_shift.start_date = d(2026, 12, 5);
        all_shift.end_date = d(2026, 12, 5);
        let p_all = plan_recurring_mutation(
            &state,
            "m-shift",
            d(2026, 12, 3),
            RecurringScope::All,
            RecurringMutationOp::Update { event: all_shift },
        )
        .unwrap();

        assert_eq!(p_all.upserts.len(), 2);
        assert_eq!(p_all.undo_before.len(), 2);
        assert_eq!(p_all.undo_after.len(), 2);

        let m2 = p_all.upserts.iter().find(|e| e.id == "m-shift").unwrap().clone();
        let ex2 = p_all.upserts.iter().find(|e| e.id == ex1.id).unwrap().clone();
        assert_eq!(m2.start_date, d(2026, 12, 3));
        assert_eq!(
            m2.recurrence_rule.as_ref().unwrap().end,
            RecurrenceEnd::Until(d(2026, 12, 12))
        );
        assert_eq!(m2.recurrence_rule.as_ref().unwrap().exdates, vec![d(2026, 12, 4)]);

        // Child exception keeps its own date/time/title, while original_start_date shifts Dec 2 -> Dec 4
        assert_eq!(ex2.title, "Custom Dec 2");
        assert_eq!(ex2.start_date, d(2026, 12, 2));
        assert_eq!(ex2.end_date, d(2026, 12, 2));
        assert_eq!(ex2.start_min, 14 * 60);
        assert_eq!(ex2.original_start_date, Some(d(2026, 12, 4)));

        // ResetException on shifted child cleanly removes shifted exdate (Dec 4) from m2
        let state2 = vec![m2, ex2.clone()];
        let p_reset = plan_recurring_mutation(
            &state2,
            &ex2.id,
            d(2026, 12, 4),
            RecurringScope::This,
            RecurringMutationOp::ResetException,
        )
        .unwrap();
        assert_eq!(p_reset.delete_ids, vec![ex2.id]);
        assert!(p_reset.upserts[0].matches_occurrence(d(2026, 12, 4)));

        // Extreme date shift near NaiveDate::MAX does not panic
        let max_ev = mk_rec("m-max", NaiveDate::MAX - Duration::days(2), Recurrence::Daily, None);
        let mut extreme_upd = max_ev.clone();
        extreme_upd.start_date = NaiveDate::MAX;
        extreme_upd.end_date = NaiveDate::MAX;
        let p_ext = plan_recurring_mutation(
            std::slice::from_ref(&max_ev),
            "m-max",
            d(2026, 1, 1),
            RecurringScope::All,
            RecurringMutationOp::Update { event: extreme_upd },
        )
        .unwrap();
        assert_eq!(p_ext.upserts.len(), 1);
    }

    #[test]
    fn weekdays_starting_saturday_promotes_following_on_monday_to_all() {
        // 2026-01-03 is Saturday; first actual weekday occurrence is Monday 2026-01-05
        let sat = d(2026, 1, 3);
        let mon = d(2026, 1, 5);
        let tue = d(2026, 1, 6);
        let master = mk_rec("wk-sat", sat, Recurrence::Weekdays, None);

        assert!(!has_occurrences_before(&master, sat));
        assert!(!has_occurrences_before(&master, mon));
        assert!(has_occurrences_before(&master, tue));

        // Update + Following on Monday (first actual occurrence) promotes cleanly to All (no zombie master)
        let mut upd_mon = master.clone();
        upd_mon.title = "Updated Mon".into();
        upd_mon.start_date = mon;
        upd_mon.end_date = mon;
        let p_upd = plan_recurring_mutation(
            std::slice::from_ref(&master),
            "wk-sat",
            mon,
            RecurringScope::Following,
            RecurringMutationOp::Update { event: upd_mon },
        )
        .unwrap();
        assert_eq!(p_upd.upserts.len(), 1);
        assert_eq!(p_upd.upserts[0].id, "wk-sat");
        assert_eq!(p_upd.upserts[0].title, "Updated Mon");
        assert!(p_upd.upserts[0].matches_occurrence(mon));
        assert!(p_upd.upserts[0].matches_occurrence(tue));

        // Delete + Following on Monday promotes cleanly to Delete All (zero zombie master left behind)
        let p_del = plan_recurring_mutation(
            std::slice::from_ref(&master),
            "wk-sat",
            mon,
            RecurringScope::Following,
            RecurringMutationOp::Delete,
        )
        .unwrap();
        assert!(p_del.upserts.is_empty());
        assert_eq!(p_del.delete_ids, vec!["wk-sat".to_string()]);
    }

    #[test]
    fn update_following_allows_moving_later_occurrence_back_onto_master_start_date() {
        let d1 = d(2026, 12, 1);
        let d3 = d(2026, 12, 3);
        let master = mk_rec("m-back", d1, Recurrence::Daily, None);

        let mut moved_back = master.clone();
        moved_back.title = "Moved Back".into();
        moved_back.start_date = d1;
        moved_back.end_date = d1;
        let plan = plan_recurring_mutation(
            std::slice::from_ref(&master),
            "m-back",
            d3,
            RecurringScope::Following,
            RecurringMutationOp::Update { event: moved_back },
        )
        .unwrap();

        let new_id = plan.primary_event_id.as_deref().unwrap();
        assert_ne!(new_id, "m-back");
        let new_master = plan.upserts.iter().find(|e| e.id == new_id).unwrap();
        assert_eq!(new_master.start_date, d1);
        assert_eq!(new_master.end_date, d1);
        assert_eq!(new_master.title, "Moved Back");
    }
}
