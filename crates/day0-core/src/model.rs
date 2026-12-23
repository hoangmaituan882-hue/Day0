use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// 界面语言（目前支持简体中文与日本語，保留向后扩展位）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppLang {
    #[default]
    Zh,
    Ja,
}

impl AppLang {
    pub const ALL: [Self; 2] = [Self::Zh, Self::Ja];

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Zh => "简体中文",
            Self::Ja => "日本語",
        }
    }
}

/// 柔和粉彩日历色系（对应参考图：薄荷绿 / 暖琥珀 / 薰衣草紫 / 珊瑚橙 / 天青蓝 / 中性灰）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarColor {
    Mint,
    Amber,
    Lavender,
    Coral,
    Sky,
    Slate,
}

impl CalendarColor {
    pub const ALL: [Self; 6] = [
        Self::Mint,
        Self::Amber,
        Self::Lavender,
        Self::Coral,
        Self::Sky,
        Self::Slate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mint => "mint",
            Self::Amber => "amber",
            Self::Lavender => "lavender",
            Self::Coral => "coral",
            Self::Sky => "sky",
            Self::Slate => "slate",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "mint" => Self::Mint,
            "amber" => Self::Amber,
            "lavender" => Self::Lavender,
            "coral" => Self::Coral,
            "sky" => Self::Sky,
            "slate" => Self::Slate,
            _ => Self::Mint,
        }
    }

    pub fn label(self) -> &'static str {
        self.label_for(AppLang::Zh)
    }

    pub fn label_for(self, lang: AppLang) -> &'static str {
        match (lang, self) {
            (AppLang::Zh, Self::Mint) => "日常 / 健康",
            (AppLang::Zh, Self::Amber) => "工作 / 交付",
            (AppLang::Zh, Self::Lavender) => "生活 / 个人",
            (AppLang::Zh, Self::Coral) => "重要 / 焦点",
            (AppLang::Zh, Self::Sky) => "学习 / 探索",
            (AppLang::Zh, Self::Slate) => "其他 / 占位",
            (AppLang::Ja, Self::Mint) => "日常・健康",
            (AppLang::Ja, Self::Amber) => "仕事・納品",
            (AppLang::Ja, Self::Lavender) => "暮らし・個人",
            (AppLang::Ja, Self::Coral) => "重要・集中",
            (AppLang::Ja, Self::Sky) => "学習・探求",
            (AppLang::Ja, Self::Slate) => "その他",
        }
    }
}

/// 日程重复规则。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recurrence {
    None,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

impl Recurrence {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Monthly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "daily" => Self::Daily,
            "weekdays" => Self::Weekdays,
            "weekly" => Self::Weekly,
            "monthly" => Self::Monthly,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        self.label_for(AppLang::Zh)
    }

    pub fn label_for(self, lang: AppLang) -> &'static str {
        match (lang, self) {
            (AppLang::Zh, Self::None) => "不重复",
            (AppLang::Zh, Self::Daily) => "每天",
            (AppLang::Zh, Self::Weekdays) => "工作日",
            (AppLang::Zh, Self::Weekly) => "每周",
            (AppLang::Zh, Self::Monthly) => "每月",
            (AppLang::Ja, Self::None) => "なし",
            (AppLang::Ja, Self::Daily) => "毎日",
            (AppLang::Ja, Self::Weekdays) => "平日",
            (AppLang::Ja, Self::Weekly) => "毎週",
            (AppLang::Ja, Self::Monthly) => "毎月",
        }
    }

    pub fn is_recurring(self) -> bool {
        !matches!(self, Self::None)
    }

    /// 判断以 `origin` 为起点的重复规则是否命中 `day`。
    pub fn matches_day(self, origin: NaiveDate, day: NaiveDate) -> bool {
        if day < origin {
            return false;
        }
        match self {
            Self::None => day == origin,
            Self::Daily => true,
            Self::Weekdays => day.weekday().num_days_from_monday() < 5,
            Self::Weekly => day.weekday() == origin.weekday(),
            Self::Monthly => day.day() == origin.day(),
        }
    }
}

/// 单条日程（含全天跨天事件、定时时间块、以及从 Todo 排入时间轴的勾选块）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub start_date: NaiveDate,
    /// 全天事件可跨多天（含当天）；非全天事件通常等于 `start_date`
    pub end_date: NaiveDate,
    pub all_day: bool,
    /// 距离当天 00:00 的分钟数（0..=1440）
    pub start_min: u16,
    pub end_min: u16,
    pub color: CalendarColor,
    pub recurrence: Recurrence,
    /// 若来自 Todo 排期，则带有勾选状态
    pub todo_id: Option<String>,
    pub completed: bool,
    /// 隐私/折叠模式（顶栏眼睛图标）开启时，是否折叠归入灰色忙碌汇总块
    pub secondary: bool,
    /// 可选自定义图标标识：`None` 表示按标题自动智能匹配，`Some("")` 表示显式隐藏图标，`Some(key)` 为指定图标
    #[serde(default)]
    pub icon: Option<String>,
}

impl CalendarEvent {
    pub fn duration_mins(&self) -> u16 {
        self.end_min.saturating_sub(self.start_min).max(15)
    }

    pub fn time_range_label(&self) -> String {
        format!(
            "{} – {}",
            format_minutes(self.start_min),
            format_minutes(self.end_min)
        )
    }
}

/// 待办事项（独立存在于右侧 Todo 抽屉，也可一键排入日历时间轴）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub due_date: Option<NaiveDate>,
    /// 0 = 普通，1 = 重要，2 = 紧急
    pub priority: u8,
    pub color: CalendarColor,
    pub completed: bool,
    pub scheduled_event_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Grid,
    Agenda,
    ScreenTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenTimeRange {
    Day,
    #[default]
    Week,
    Month,
    Year,
}

impl ScreenTimeRange {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Year];

    pub fn index(self) -> usize {
        match self {
            Self::Day => 0,
            Self::Week => 1,
            Self::Month => 2,
            Self::Year => 3,
        }
    }
}

fn default_st_bucket_mins() -> u16 {
    15
}

fn default_true() -> bool {
    true
}

fn default_st_day_cols() -> u8 {
    6
}

fn default_st_day_merge_mins() -> u16 {
    5
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TodoFilter {
    Active,
    Today,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardStyle {
    #[default]
    Classic,
    Solid,
}

impl CardStyle {
    pub const ALL: [Self; 2] = [Self::Classic, Self::Solid];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppPrefs {
    pub days_count: usize,
    pub hour_height: f32,
    pub sidebar_open: bool,
    pub todo_open: bool,
    pub view_mode: ViewMode,
    pub dark_mode: bool,
    pub focus_mask: bool,
    #[serde(default)]
    pub show_lunar: bool,
    #[serde(default)]
    pub lang: AppLang,
    #[serde(default)]
    pub card_style: CardStyle,
    #[serde(default)]
    pub has_completed_onboarding: bool,
    /// 网格视图下开启「对照」双轨（左规划日程 / 右 ClipFlow 屏幕时间轨迹）
    #[serde(default)]
    pub grid_compare_screen_time: bool,
    /// 屏幕时间视图子范围（日 / 周 / 月 / 年）
    #[serde(default)]
    pub screen_time_range: ScreenTimeRange,
    /// 屏幕时间分桶聚合粒度（5 / 15 / 30 / 60 分钟，默认 15m 对齐 Hindsight）
    #[serde(default = "default_st_bucket_mins")]
    pub screen_time_bucket_mins: u16,
    /// 可选手动覆盖的 ClipFlow 数据目录（为空时自动探测环境变量 / runtime.json / 默认目录）
    #[serde(default)]
    pub clipflow_data_dir: Option<String>,
    /// 屏幕时间日视图：是否折叠 >=25m 离开空白（对齐 ClipFlow 简洁版时间轴）
    #[serde(default = "default_true")]
    pub st_day_fold_away: bool,
    /// 屏幕时间日视图：并行主题列数上限（4 / 6 / 8，默认 6）
    #[serde(default = "default_st_day_cols")]
    pub st_day_max_cols: u8,
    /// 屏幕时间日视图：同列块合并间隔（0 / 2 / 5 / 15 分钟，默认 5m）
    #[serde(default = "default_st_day_merge_mins")]
    pub st_day_merge_mins: u16,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            days_count: 8,
            hour_height: 56.0,
            sidebar_open: false,
            todo_open: false,
            view_mode: ViewMode::Grid,
            dark_mode: false,
            focus_mask: false,
            show_lunar: false,
            lang: AppLang::Zh,
            card_style: CardStyle::Classic,
            has_completed_onboarding: false,
            grid_compare_screen_time: false,
            screen_time_range: ScreenTimeRange::Week,
            screen_time_bucket_mins: 15,
            clipflow_data_dir: None,
            st_day_fold_away: true,
            st_day_max_cols: 6,
            st_day_merge_mins: 5,
        }
    }
}

pub fn format_minutes(mins: u16) -> String {
    let clamped = mins.min(24 * 60);
    let h = clamped / 60;
    let m = clamped % 60;
    format!("{h}:{m:02}")
}

pub fn format_duration_short(mins: u16) -> String {
    let h = mins / 60;
    let m = mins % 60;
    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m:02}m"),
    }
}

/// Hindsight 风格紧凑毫秒时长格式化（`< 1m` 显秒如 `44s`，`< 1h` 显分如 `38m`，`>= 1h` 显 `4h 25m`）。
pub fn format_duration_ms(ms: i64) -> String {
    let total_secs = (ms.max(0) + 500) / 1000;
    if total_secs < 60 {
        return format!("{}s", total_secs.max(1));
    }
    let total_mins = (total_secs + 30) / 60;
    let h = total_mins / 60;
    let m = total_mins % 60;
    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

pub fn weekday_short(d: NaiveDate, lang: AppLang) -> &'static str {
    match (lang, d.weekday()) {
        (AppLang::Zh, chrono::Weekday::Mon) => "周一",
        (AppLang::Zh, chrono::Weekday::Tue) => "周二",
        (AppLang::Zh, chrono::Weekday::Wed) => "周三",
        (AppLang::Zh, chrono::Weekday::Thu) => "周四",
        (AppLang::Zh, chrono::Weekday::Fri) => "周五",
        (AppLang::Zh, chrono::Weekday::Sat) => "周六",
        (AppLang::Zh, chrono::Weekday::Sun) => "周日",
        (AppLang::Ja, chrono::Weekday::Mon) => "月",
        (AppLang::Ja, chrono::Weekday::Tue) => "火",
        (AppLang::Ja, chrono::Weekday::Wed) => "水",
        (AppLang::Ja, chrono::Weekday::Thu) => "木",
        (AppLang::Ja, chrono::Weekday::Fri) => "金",
        (AppLang::Ja, chrono::Weekday::Sat) => "土",
        (AppLang::Ja, chrono::Weekday::Sun) => "日",
    }
}

pub fn weekday_long(d: NaiveDate, lang: AppLang) -> &'static str {
    match (lang, d.weekday()) {
        (AppLang::Zh, chrono::Weekday::Mon) => "星期一",
        (AppLang::Zh, chrono::Weekday::Tue) => "星期二",
        (AppLang::Zh, chrono::Weekday::Wed) => "星期三",
        (AppLang::Zh, chrono::Weekday::Thu) => "星期四",
        (AppLang::Zh, chrono::Weekday::Fri) => "星期五",
        (AppLang::Zh, chrono::Weekday::Sat) => "星期六",
        (AppLang::Zh, chrono::Weekday::Sun) => "星期日",
        (AppLang::Ja, chrono::Weekday::Mon) => "月曜日",
        (AppLang::Ja, chrono::Weekday::Tue) => "火曜日",
        (AppLang::Ja, chrono::Weekday::Wed) => "水曜日",
        (AppLang::Ja, chrono::Weekday::Thu) => "木曜日",
        (AppLang::Ja, chrono::Weekday::Fri) => "金曜日",
        (AppLang::Ja, chrono::Weekday::Sat) => "土曜日",
        (AppLang::Ja, chrono::Weekday::Sun) => "日曜日",
    }
}

pub fn weekday_short_zh(d: NaiveDate) -> &'static str {
    weekday_short(d, AppLang::Zh)
}

pub fn weekday_long_zh(d: NaiveDate) -> &'static str {
    weekday_long(d, AppLang::Zh)
}
