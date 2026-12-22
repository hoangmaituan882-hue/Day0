use chrono::{Datelike, NaiveDate};

use crate::model::AppLang;

/// 1900–2100 年农历压缩查找表（每项编码当年闰月与 12 个月的大小月信息）：
/// - bit 16 (`0x10000`)：闰月为大月 (30天) 还是小月 (29天)
/// - bit 15..4 (`0x8000 >> (m - 1)`)：农历第 m 月 (1..=12) 为大月 (1) 还是小月 (0)
/// - bit 3..0 (`& 0x0f`)：当年闰几月（0 表示无闰月）
const LUNAR_INFO: [u32; 201] = [
    0x04bd8, 0x04ae0, 0x0a570, 0x054d5, 0x0d260, 0x0d950, 0x16554, 0x056a0, 0x09ad0, 0x055d2,
    0x04ae0, 0x0a5b6, 0x0a4d0, 0x0d250, 0x1d255, 0x0b540, 0x0d6a0, 0x0ada2, 0x095b0, 0x14977,
    0x04970, 0x0a4b0, 0x0b4b5, 0x06a50, 0x06d40, 0x1ab54, 0x02b60, 0x09570, 0x052f2, 0x04970,
    0x06566, 0x0d4a0, 0x0ea50, 0x06e95, 0x05ad0, 0x02b60, 0x186e3, 0x092e0, 0x1c8d7, 0x0c950,
    0x0d4a0, 0x1d8a6, 0x0b550, 0x056a0, 0x1a5b4, 0x025d0, 0x092d0, 0x0d2b2, 0x0a950, 0x0b557,
    0x06ca0, 0x0b550, 0x15355, 0x04da0, 0x0a5b0, 0x14573, 0x052b0, 0x0a9a8, 0x0e950, 0x06aa0,
    0x0aea6, 0x0ab50, 0x04b60, 0x0aae4, 0x0a570, 0x05260, 0x0f263, 0x0d950, 0x05b57, 0x056a0,
    0x096d0, 0x04dd5, 0x04ad0, 0x0a4d0, 0x0d4d4, 0x0d250, 0x0d558, 0x0b540, 0x0b6a0, 0x195a6,
    0x095b0, 0x049b0, 0x0a974, 0x0a4b0, 0x0b27a, 0x06a50, 0x06d40, 0x0af46, 0x0ab60, 0x09570,
    0x04af5, 0x04970, 0x064b0, 0x074a3, 0x0ea50, 0x06b58, 0x05ac0, 0x0ab60, 0x096d5, 0x092e0,
    0x0c960, 0x0d954, 0x0d4a0, 0x0da50, 0x07552, 0x056a0, 0x0abb7, 0x025d0, 0x092d0, 0x0cab5,
    0x0a950, 0x0b4a0, 0x0baa4, 0x0ad50, 0x055d9, 0x04ba0, 0x0a5b0, 0x15176, 0x052b0, 0x0a930,
    0x07954, 0x06aa0, 0x0ad50, 0x05b52, 0x04b60, 0x0a6e6, 0x0a4e0, 0x0d260, 0x0ea65, 0x0d530,
    0x05aa0, 0x076a3, 0x096d0, 0x04afb, 0x04ad0, 0x0a4d0, 0x1d0b6, 0x0d250, 0x0d520, 0x0dd45,
    0x0b5a0, 0x056d0, 0x055b2, 0x049b0, 0x0a577, 0x0a4b0, 0x0aa50, 0x1b255, 0x06d20, 0x0ada0,
    0x14b63, 0x09370, 0x049f8, 0x04970, 0x064b0, 0x168a6, 0x0ea50, 0x06b20, 0x1a6c4, 0x0aae0,
    0x092e0, 0x0d2e3, 0x0c960, 0x0d557, 0x0d4a0, 0x0da50, 0x05d55, 0x056a0, 0x0a6d0, 0x055d4,
    0x052d0, 0x0a9b8, 0x0a950, 0x0b4a0, 0x0b6a6, 0x0ad50, 0x055a0, 0x0aba4, 0x0a5b0, 0x052b0,
    0x0b273, 0x06930, 0x07337, 0x06aa0, 0x0ad50, 0x14b55, 0x04b60, 0x0a570, 0x054e4, 0x0d160,
    0x0e968, 0x0d520, 0x0daa0, 0x16aa6, 0x056d0, 0x04ae0, 0x0a9d4, 0x0a2d0, 0x0d150, 0x0f252,
    0x0d520,
];

const LUNAR_MONTHS_ZH: [&str; 12] = [
    "正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月",
];

const LUNAR_DAYS_ZH: [&str; 30] = [
    "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十",
    "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
    "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LunarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub is_leap: bool,
}

fn leap_month(year: i32) -> u8 {
    (LUNAR_INFO[(year - 1900) as usize] & 0x0f) as u8
}

fn leap_days(year: i32) -> i64 {
    if leap_month(year) != 0 {
        if (LUNAR_INFO[(year - 1900) as usize] & 0x10000) != 0 {
            30
        } else {
            29
        }
    } else {
        0
    }
}

fn month_days(year: i32, month: u8) -> i64 {
    if (LUNAR_INFO[(year - 1900) as usize] & (0x10000 >> month)) != 0 {
        30
    } else {
        29
    }
}

fn year_days(year: i32) -> i64 {
    let mut sum = 348_i64;
    let info = LUNAR_INFO[(year - 1900) as usize];
    let mut mask = 0x8000_u32;
    while mask > 0x08 {
        if (info & mask) != 0 {
            sum += 1;
        }
        mask >>= 1;
    }
    sum + leap_days(year)
}

/// 将公历日期换算为 1900–2100 范围内的农历日期。
pub fn solar_to_lunar(date: NaiveDate) -> Option<LunarDate> {
    let base = NaiveDate::from_ymd_opt(1900, 1, 31)?;
    let mut offset = (date - base).num_days();
    if offset < 0 || date.year() > 2100 {
        return None;
    }

    let mut lunar_year = 1900_i32;
    while lunar_year < 2100 {
        let days = year_days(lunar_year);
        if offset < days {
            break;
        }
        offset -= days;
        lunar_year += 1;
    }

    let leap = leap_month(lunar_year);
    let mut is_leap = false;
    let mut lunar_month = 1_u8;

    while lunar_month <= 12 {
        let days = if is_leap {
            leap_days(lunar_year)
        } else {
            month_days(lunar_year, lunar_month)
        };
        if offset < days {
            break;
        }
        offset -= days;

        if leap > 0 && lunar_month == leap && !is_leap {
            is_leap = true;
        } else {
            if is_leap {
                is_leap = false;
            }
            lunar_month += 1;
        }
    }

    Some(LunarDate {
        year: lunar_year,
        month: lunar_month.min(12),
        day: (offset + 1) as u8,
        is_leap,
    })
}

/// 返回适合展示在日列头/迷你月历的紧凑农历标签（自动标出主要传统节日与初一月份）。
pub fn lunar_short_label(date: NaiveDate, lang: AppLang) -> String {
    let Some(l) = solar_to_lunar(date) else {
        return String::new();
    };
    match lang {
        AppLang::Zh => {
            if !l.is_leap {
                match (l.month, l.day) {
                    (1, 1) => return "春节".to_string(),
                    (1, 15) => return "元宵".to_string(),
                    (5, 5) => return "端午".to_string(),
                    (7, 7) => return "七夕".to_string(),
                    (8, 15) => return "中秋".to_string(),
                    (9, 9) => return "重阳".to_string(),
                    (12, 8) => return "腊八".to_string(),
                    _ => {}
                }
            }
            if l.day == 1 {
                let m = LUNAR_MONTHS_ZH[(l.month as usize).saturating_sub(1).min(11)];
                if l.is_leap {
                    format!("闰{m}")
                } else {
                    m.to_string()
                }
            } else {
                LUNAR_DAYS_ZH[(l.day as usize).saturating_sub(1).min(29)].to_string()
            }
        }
        AppLang::Ja => {
            if !l.is_leap && l.month == 1 && l.day == 1 {
                return "旧正月".to_string();
            }
            if l.day == 1 {
                if l.is_leap {
                    format!("閏{}月", l.month)
                } else {
                    format!("旧{}月", l.month)
                }
            } else {
                format!("旧{}/{}", l.month, l.day)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_spring_festivals_match() {
        let d2025 = NaiveDate::from_ymd_opt(2025, 1, 29).unwrap();
        let l2025 = solar_to_lunar(d2025).unwrap();
        assert_eq!((l2025.year, l2025.month, l2025.day, l2025.is_leap), (2025, 1, 1, false));
        assert_eq!(lunar_short_label(d2025, AppLang::Zh), "春节");
        assert_eq!(lunar_short_label(d2025, AppLang::Ja), "旧正月");

        let d2026 = NaiveDate::from_ymd_opt(2026, 2, 17).unwrap();
        let l2026 = solar_to_lunar(d2026).unwrap();
        assert_eq!((l2026.year, l2026.month, l2026.day, l2026.is_leap), (2026, 1, 1, false));

        let mid_autumn_2026 = NaiveDate::from_ymd_opt(2026, 9, 25).unwrap();
        assert_eq!(lunar_short_label(mid_autumn_2026, AppLang::Zh), "中秋");
    }
}
