use std::collections::{BTreeMap, BTreeSet};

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

/// 10 种语义日历色系（兼容 Day0 粉彩 / Apple 日历 / 微软 Outlook 配色方案，按光谱顺序排列）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarColor {
    Coral,
    Amber,
    Sun,
    Mint,
    Teal,
    Sky,
    Lavender,
    Rose,
    Mocha,
    Slate,
}

impl CalendarColor {
    pub const ALL: [Self; 10] = [
        Self::Coral,
        Self::Amber,
        Self::Sun,
        Self::Mint,
        Self::Teal,
        Self::Sky,
        Self::Lavender,
        Self::Rose,
        Self::Mocha,
        Self::Slate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coral => "coral",
            Self::Amber => "amber",
            Self::Sun => "sun",
            Self::Mint => "mint",
            Self::Teal => "teal",
            Self::Sky => "sky",
            Self::Lavender => "lavender",
            Self::Rose => "rose",
            Self::Mocha => "mocha",
            Self::Slate => "slate",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "coral" | "red" => Self::Coral,
            "amber" | "orange" => Self::Amber,
            "sun" | "yellow" | "gold" => Self::Sun,
            "mint" | "green" => Self::Mint,
            "teal" | "cyan" => Self::Teal,
            "sky" | "blue" => Self::Sky,
            "lavender" | "purple" => Self::Lavender,
            "rose" | "pink" | "maroon" => Self::Rose,
            "mocha" | "brown" => Self::Mocha,
            "slate" | "gray" | "grey" => Self::Slate,
            _ => Self::Mint,
        }
    }

    pub fn label(self) -> &'static str {
        self.label_for(AppLang::Zh)
    }

    pub fn label_for(self, lang: AppLang) -> &'static str {
        match (lang, self) {
            (AppLang::Zh, Self::Coral) => "重要 / 焦点",
            (AppLang::Zh, Self::Amber) => "工作 / 交付",
            (AppLang::Zh, Self::Sun) => "提醒 / 灵感",
            (AppLang::Zh, Self::Mint) => "日常 / 健康",
            (AppLang::Zh, Self::Teal) => "专注 / 深度",
            (AppLang::Zh, Self::Sky) => "学习 / 探索",
            (AppLang::Zh, Self::Lavender) => "生活 / 个人",
            (AppLang::Zh, Self::Rose) => "社交 / 约会",
            (AppLang::Zh, Self::Mocha) => "家庭 / 事务",
            (AppLang::Zh, Self::Slate) => "其他 / 占位",
            (AppLang::Ja, Self::Coral) => "重要・集中",
            (AppLang::Ja, Self::Amber) => "仕事・納品",
            (AppLang::Ja, Self::Sun) => "リマインド",
            (AppLang::Ja, Self::Mint) => "日常・健康",
            (AppLang::Ja, Self::Teal) => "フォーカス",
            (AppLang::Ja, Self::Sky) => "学習・探求",
            (AppLang::Ja, Self::Lavender) => "暮らし・個人",
            (AppLang::Ja, Self::Rose) => "予定・交流",
            (AppLang::Ja, Self::Mocha) => "家族・管理",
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
    Yearly,
}

impl Recurrence {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Monthly,
        Self::Yearly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "daily" => Self::Daily,
            "weekdays" => Self::Weekdays,
            "weekly" => Self::Weekly,
            "monthly" => Self::Monthly,
            "yearly" => Self::Yearly,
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
            (AppLang::Zh, Self::Yearly) => "每年",
            (AppLang::Ja, Self::None) => "なし",
            (AppLang::Ja, Self::Daily) => "毎日",
            (AppLang::Ja, Self::Weekdays) => "平日",
            (AppLang::Ja, Self::Weekly) => "毎週",
            (AppLang::Ja, Self::Monthly) => "毎月",
            (AppLang::Ja, Self::Yearly) => "毎年",
        }
    }

    pub fn is_recurring(self) -> bool {
        !matches!(self, Self::None)
    }

    /// 判断以 `origin` 为起点的基础重复规则是否命中 `day`（含月末智能钳制与闰年 2/29 → 2/28 钳制）。
    pub fn matches_day(self, origin: NaiveDate, day: NaiveDate) -> bool {
        if day < origin {
            return false;
        }
        match self {
            Self::None => day == origin,
            Self::Daily => true,
            Self::Weekdays => day.weekday().num_days_from_monday() < 5,
            Self::Weekly => day.weekday() == origin.weekday(),
            Self::Monthly => {
                day.day()
                    == origin
                        .day()
                        .min(crate::recurrence::days_in_month(day.year(), day.month()))
            }
            Self::Yearly => {
                day.month() == origin.month()
                    && day.day()
                        == origin
                            .day()
                            .min(crate::recurrence::days_in_month(day.year(), day.month()))
            }
        }
    }
}

fn default_rec_interval() -> u16 {
    1
}

fn is_one_u16(v: &u16) -> bool {
    *v == 1
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// 月重复模式：按每月日期（含月末智能钳制）或按第 N 个/最后一个周几。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MonthlyRuleMode {
    #[default]
    DayOfMonth,
    /// `nth` ∈ {1, 2, 3, 4, -1}（-1 表示最后一个），`weekday` ∈ 0..=6（0=周一 .. 6=周日）
    NthWeekday { nth: i8, weekday: u8 },
}

impl MonthlyRuleMode {
    pub fn is_default(&self) -> bool {
        matches!(self, Self::DayOfMonth)
    }
}

/// 重复结束条件：永不结束 / 截止至某日（含）/ 固定重复次数。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RecurrenceEnd {
    #[default]
    Never,
    Until(NaiveDate),
    Count(u32),
}

impl RecurrenceEnd {
    pub fn is_never(&self) -> bool {
        matches!(self, Self::Never)
    }
}

/// 重复事件的高级规则扩展（全默认值时可规范化为 `None`，保持旧版序列化零开销）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecurrenceRule {
    /// 重复间隔（1..=99，默认 1）
    #[serde(default = "default_rec_interval", skip_serializing_if = "is_one_u16")]
    pub interval: u16,
    /// 每周多选星期位掩码（bit 0 = 周一 .. bit 6 = 周日；0 表示沿用 `start_date` 星期）
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub by_weekdays: u8,
    /// 每月重复模式（按日期 / 按第 N 个或最后一个周几）
    #[serde(default, skip_serializing_if = "MonthlyRuleMode::is_default")]
    pub monthly_mode: MonthlyRuleMode,
    /// 重复结束条件
    #[serde(default, skip_serializing_if = "RecurrenceEnd::is_never")]
    pub end: RecurrenceEnd,
    /// 被单次跳过或已拆分为独立例外事件的排除日期（始终升序去重）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exdates: Vec<NaiveDate>,
}

impl Default for RecurrenceRule {
    fn default() -> Self {
        Self {
            interval: 1,
            by_weekdays: 0,
            monthly_mode: MonthlyRuleMode::DayOfMonth,
            end: RecurrenceEnd::Never,
            exdates: Vec::new(),
        }
    }
}

impl RecurrenceRule {
    /// 钳制 `interval` 至 `1..=99`、掩码 `by_weekdays &= 0x7F`、规范化 `NthWeekday` 并排序去重 `exdates`；
    /// 若全部为默认值则返回 `None`。
    pub fn normalized(mut self) -> Option<Self> {
        self.interval = self.interval.clamp(1, 99);
        self.by_weekdays &= 0x7F;
        if let MonthlyRuleMode::NthWeekday { nth, weekday } = self.monthly_mode {
            let clean_nth = match nth {
                1..=4 => nth,
                n if n < 0 => -1,
                _ => 4,
            };
            self.monthly_mode = MonthlyRuleMode::NthWeekday {
                nth: clean_nth,
                weekday: weekday.min(6),
            };
        }
        self.exdates.sort_unstable();
        self.exdates.dedup();
        if self.interval == 1
            && self.by_weekdays == 0
            && self.monthly_mode.is_default()
            && self.end.is_never()
            && self.exdates.is_empty()
        {
            None
        } else {
            Some(self)
        }
    }
}

/// 附属于单个定时事项的「开始前准备 / 行程时间」类型（仅在时间网格/日视图中展示，附着于主卡片上方）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrepKind {
    #[default]
    None,
    Drive,
    Bike,
    Walk,
    Transit,
    Prep,
}

impl PrepKind {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Drive,
        Self::Bike,
        Self::Walk,
        Self::Transit,
        Self::Prep,
    ];

    pub const ACTIVE: [Self; 5] = [
        Self::Drive,
        Self::Bike,
        Self::Walk,
        Self::Transit,
        Self::Prep,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Drive => "drive",
            Self::Bike => "bike",
            Self::Walk => "walk",
            Self::Transit => "transit",
            Self::Prep => "prep",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "drive" | "car" => Self::Drive,
            "bike" | "cycling" => Self::Bike,
            "walk" | "foot" => Self::Walk,
            "transit" | "train" | "bus" | "subway" => Self::Transit,
            "prep" | "buffer" => Self::Prep,
            _ => Self::None,
        }
    }

    pub fn label_for(self, lang: AppLang) -> &'static str {
        match (lang, self) {
            (AppLang::Zh, Self::None) => "无",
            (AppLang::Zh, Self::Drive) => "驾车",
            (AppLang::Zh, Self::Bike) => "骑行",
            (AppLang::Zh, Self::Walk) => "步行",
            (AppLang::Zh, Self::Transit) => "乘车",
            (AppLang::Zh, Self::Prep) => "准备",
            (AppLang::Ja, Self::None) => "なし",
            (AppLang::Ja, Self::Drive) => "車",
            (AppLang::Ja, Self::Bike) => "自転車",
            (AppLang::Ja, Self::Walk) => "徒歩",
            (AppLang::Ja, Self::Transit) => "電車",
            (AppLang::Ja, Self::Prep) => "準備",
        }
    }

    #[inline]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    #[inline]
    pub const fn or_default_prep(self) -> Self {
        match self {
            Self::None => Self::Prep,
            other => other,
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
    /// 混合卡片模式（`CardStyle::Mixed`）下的单卡强调标记：`false` 为默认柔和卡片，`true` 为右键切换后的饱和色块卡片
    #[serde(default)]
    pub solid_accent: bool,
    /// 开始前行程/准备时间（分钟，0 表示无，最大 180 分钟，仅附着于主定时卡片上方显示）
    #[serde(default)]
    pub prep_mins: u16,
    /// 开始前行程/准备类型标签（驾车 / 骑行 / 步行 / 乘车 / 准备）
    #[serde(default)]
    pub prep_kind: PrepKind,
    /// 右键切换的单卡斜纹虚线背景样式（适合标记待定/轻量事项）
    #[serde(default)]
    pub striped: bool,
    /// 外部日历来源标识（如 `gcal:primary` 或 `ics:<feed_id>`；`None` 表示本地自建日程）
    #[serde(default)]
    pub external_source: Option<String>,
    /// 外部日历事件唯一 ID（Google Calendar Event ID 或 iCalendar UID）
    #[serde(default)]
    pub external_id: Option<String>,
    /// 高级重复规则（间隔 / 多选星期 / 月度第 N 个周几 / 结束条件 / 排除日期）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_rule: Option<RecurrenceRule>,
    /// 若本条为单次例外事件，指向所属重复主系列的 ID
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_parent_id: Option<String>,
    /// 若本条为单次例外事件，记录其原本对应的重复发生日期（RECURRENCE-ID）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_start_date: Option<NaiveDate>,
}

pub const MAX_PREP_MINS: u16 = 180;
pub const MAX_DAY_END_HOUR: u8 = 28;
pub const MAX_DAY_END_MINS: u16 = (MAX_DAY_END_HOUR as u16) * 60;

impl CalendarEvent {
    /// 实际生效的开始前行程/准备分钟数（自动钳制在 `0..=min(MAX_PREP_MINS, start_min)`，全天事件始终为 0）。
    #[inline]
    pub fn effective_prep_mins(&self) -> u16 {
        if self.all_day || self.prep_mins == 0 {
            0
        } else {
            self.prep_mins.min(MAX_PREP_MINS).min(self.start_min)
        }
    }

    /// 实际生效的行程/准备类型（若 `prep_mins > 0` 但类型为 `None`，自动回退为 `PrepKind::Prep`）。
    #[inline]
    pub fn effective_prep_kind(&self) -> PrepKind {
        if self.effective_prep_mins() == 0 {
            PrepKind::None
        } else {
            self.prep_kind.or_default_prep()
        }
    }
    /// 真实结束分钟数（支持单日跨午夜 `1441..=1680`，也兼容跨日存储的 `end_date > start_date` 定时事件）。
    pub fn effective_end_min(&self) -> u16 {
        let raw_end = if !self.all_day && self.end_date > self.start_date && self.end_min < self.start_min {
            (24 * 60_u16).saturating_add(self.end_min)
        } else {
            self.end_min
        };
        raw_end.max(self.start_min.saturating_add(15)).min(MAX_DAY_END_MINS)
    }

    pub fn duration_mins(&self) -> u16 {
        self.effective_end_min()
            .saturating_sub(self.start_min)
            .max(15)
    }

    pub fn time_range_label(&self) -> String {
        format!(
            "{} – {}",
            format_minutes(self.start_min),
            format_minutes(self.effective_end_min())
        )
    }

    /// 判断本条日程在 `day` 是否存在有效发生（支持高级重复规则、月末钳制、结束条件与排除日期）。
    pub fn matches_occurrence(&self, day: NaiveDate) -> bool {
        crate::recurrence::matches_occurrence(self, day)
    }

    /// 判断本条日程是否属于某个重复主系列的单次例外事件。
    pub fn is_recurring_exception(&self) -> bool {
        self.recurrence_parent_id
            .as_deref()
            .is_some_and(|s| !s.is_empty())
    }

    /// 返回面向界面展示的简明重复摘要（中/日文，不含 ` · ` 中点连接符）。
    pub fn recurrence_summary(&self, lang: AppLang) -> String {
        crate::recurrence::format_recurrence_summary(self, lang)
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
    Month,
    Year,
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

fn default_day_end_hour() -> u8 {
    24
}

fn default_weather_city_name() -> String {
    "北京市".to_string()
}

fn default_weather_location_key() -> String {
    "weathercn:101010100".to_string()
}

fn default_weather_lat() -> String {
    "39.904".to_string()
}

fn default_weather_lon() -> String {
    "116.408".to_string()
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
    Mixed,
}

impl CardStyle {
    pub const ALL: [Self; 3] = [Self::Classic, Self::Solid, Self::Mixed];

    /// 判断单张日程卡片在当前全局卡片样式下是否应渲染为饱和色块。
    #[inline]
    pub const fn is_solid_for(self, solid_accent: bool) -> bool {
        match self {
            Self::Classic => false,
            Self::Solid => true,
            Self::Mixed => solid_accent,
        }
    }

    /// 将单张日程卡片解析为实际渲染样式（`Classic` 或 `Solid`）。
    #[inline]
    pub const fn resolve_for(self, solid_accent: bool) -> Self {
        if self.is_solid_for(solid_accent) {
            Self::Solid
        } else {
            Self::Classic
        }
    }
}

/// 窗口与外壳材质风格（极简纯色 / 液态玻璃 Mica 云母）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiTheme {
    #[default]
    Minimal,
    Glass,
}

impl UiTheme {
    pub const ALL: [Self; 2] = [Self::Minimal, Self::Glass];
}

/// 日程卡片配色方案：Day0 粉彩 / Apple 苹果日历 HIG / Microsoft 微软 Outlook Fluent。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    #[default]
    Day0,
    Apple,
    Microsoft,
}

impl ColorScheme {
    pub const ALL: [Self; 3] = [Self::Day0, Self::Apple, Self::Microsoft];
}

/// 日/网格视图：导航与水平滚动步进距离（按天丝滑平移 / 半页 / 整页）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GridScrollStep {
    #[default]
    OneDay,
    HalfPage,
    Page,
}

impl GridScrollStep {
    pub const ALL: [Self; 3] = [Self::OneDay, Self::HalfPage, Self::Page];

    pub fn index(self) -> usize {
        match self {
            Self::OneDay => 0,
            Self::HalfPage => 1,
            Self::Page => 2,
        }
    }

    /// 根据当前可见天数计算单次步进跨越的天数（始终 >= 1）。
    pub fn step_days(self, visible_days: usize) -> i64 {
        let vis = visible_days.clamp(1, 14) as i64;
        match self {
            Self::OneDay => 1,
            Self::HalfPage => (vis / 2).max(1),
            Self::Page => vis,
        }
    }
}

/// 月视图：非本月（上月/下月）日期与事件的显示策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonthAdjacentEvents {
    Show,
    #[default]
    Fade,
    Hide,
}

impl MonthAdjacentEvents {
    pub const ALL: [Self; 3] = [Self::Show, Self::Fade, Self::Hide];
}

/// 月视图：已过日期（早于今天）事件的视觉弱化策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonthPastEvents {
    #[default]
    Normal,
    Dim,
    Gray,
}

impl MonthPastEvents {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Dim, Self::Gray];
}

/// 月视图：每日定时事项的排序顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonthSortOrder {
    #[default]
    Time,
    Color,
    Title,
    Calendar,
}

impl MonthSortOrder {
    pub const ALL: [Self; 4] = [Self::Time, Self::Color, Self::Title, Self::Calendar];
}

/// 月视图：滚轮翻月与滑入过渡方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonthScrollDirection {
    #[default]
    Vertical,
    Horizontal,
}

impl MonthScrollDirection {
    pub const ALL: [Self; 2] = [Self::Vertical, Self::Horizontal];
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
    /// 日程卡片配色方案（Day0 / Apple 苹果日历 / Microsoft 微软日历）
    #[serde(default)]
    pub color_scheme: ColorScheme,
    /// 界面外框/顶栏/浮层材质风格（Minimal 极简纯色 / Glass 液态玻璃 Mica）
    #[serde(default)]
    pub ui_theme: UiTheme,
    #[serde(default)]
    pub has_completed_onboarding: bool,
    /// 是否启用 ClipFlow 屏幕时间联动（关闭时零 SQLite 连接、零后台轮询、零内存缓存）
    #[serde(default = "default_true")]
    pub screen_time_enabled: bool,
    /// 网格视图下开启「对照」双轨（左规划日程 / 右 ClipFlow 屏幕时间轨迹）
    #[serde(default)]
    pub grid_compare_screen_time: bool,
    /// 屏幕时间视图子范围（日 / 周 / 月 / 年）
    #[serde(default)]
    pub screen_time_range: ScreenTimeRange,
    /// 屏幕时间分桶聚合粒度（5 / 15 / 30 / 60 分钟，默认 15m 对齐 Hindsight）
    #[serde(default = "default_st_bucket_mins")]
    pub screen_time_bucket_mins: u16,
    /// 屏幕时间聚合粒度是否随垂直密度自适应（开启时根据 hour_height 自动切换 1h / 30m / 15m）
    #[serde(default = "default_true")]
    pub st_bucket_auto: bool,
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
    /// 单日时间轴结束时刻（24 = 0:00 标准，25..=28 = 次日 1:00..4:00，支持深夜事件同日显示）
    #[serde(default = "default_day_end_hour")]
    pub day_end_hour: u8,
    /// 日/网格视图：点击导航或滚轮水平移动时的步进距离（默认按 1 天丝滑平移，保留今日上下文）
    #[serde(default)]
    pub grid_scroll_step: GridScrollStep,
    /// 日/网格视图：过去日期事件的视觉弱化策略（正常 / 半透明 / 灰色）
    #[serde(default)]
    pub grid_past_events: MonthPastEvents,
    /// 月视图定时事项是否将时间显示在标题右侧（如 `Yoga   7:00`）
    #[serde(default)]
    pub month_time_after_title: bool,
    /// 月视图：上个月与下个月事件显示方式（显示 / 淡出 / 隐藏）
    #[serde(default)]
    pub month_adjacent_events: MonthAdjacentEvents,
    /// 月视图：过去日期事件的弱化样式（正常 / 半透明 / 灰色）
    #[serde(default)]
    pub month_past_events: MonthPastEvents,
    /// 月视图：每日最多显示项目数（`0` = 自动全部，`3..=10` = 显式上限）
    #[serde(default)]
    pub month_items_per_day: u8,
    /// 月视图：每日事项排序方式（时间 / 颜色 / 标题 / 日历）
    #[serde(default)]
    pub month_sort_order: MonthSortOrder,
    /// 月视图：长标题最多自动换行至两行（关闭时单行截断）
    #[serde(default = "default_true")]
    pub month_title_two_lines: bool,
    /// 月视图：滚动与翻月方向（上下 / 左右）
    #[serde(default)]
    pub month_scroll_direction: MonthScrollDirection,
    /// 月视图右键空白处手动切换为深色（或反色对比）的独立日期集合
    #[serde(default)]
    pub month_dark_days: BTreeSet<NaiveDate>,
    /// 所有视图下的事项卡片是否使用直角（`false` = 默认圆角，`true` = 直角）
    #[serde(default)]
    pub sharp_card_corners: bool,
    /// 日/网格视图下是否将卡片时间移至底部并显示完整起止时间（`false` = 顶部开始时刻，`true` = 底部起止时间）
    #[serde(default)]
    pub card_time_at_bottom: bool,
    /// 是否开启未来 7 天小米天气显示（关闭时零网络请求）
    #[serde(default)]
    pub weather_enabled: bool,
    /// 当前选中城市名称（小米天气）
    #[serde(default = "default_weather_city_name")]
    pub weather_city_name: String,
    /// 小米天气城市标识（如 `weathercn:101010100` 或 `accu:226396`）
    #[serde(default = "default_weather_location_key")]
    pub weather_location_key: String,
    #[serde(default = "default_weather_lat")]
    pub weather_lat: String,
    #[serde(default = "default_weather_lon")]
    pub weather_lon: String,
    /// 按日期保存的用户右键标记图标（如出行日放 `"plane"`）
    #[serde(default)]
    pub day_icons: BTreeMap<NaiveDate, String>,
    /// 启动后自动从 GitHub 检查新版本（默认开启，静默后台检查不阻塞启动）
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// 用户主动跳过的新版本号（如 `"1.1.0"`），自动检查时不再主动弹窗打扰
    #[serde(default)]
    pub skipped_update_version: String,
    /// 用户最近一次已阅读的更新公告版本号（升级至新版本首次启动时自动弹出一次）
    #[serde(default)]
    pub last_seen_announcement_version: String,
}

impl AppPrefs {
    pub fn clamped_day_end_hour(&self) -> u8 {
        self.day_end_hour.clamp(24, MAX_DAY_END_HOUR)
    }

    pub fn day_end_mins(&self) -> u16 {
        (self.clamped_day_end_hour() as u16) * 60
    }

    /// 返回事项卡片圆角半径：开启直角模式时统一返回 `0.0`，否则返回默认圆角 `rounded`。
    #[inline]
    pub const fn card_radius(&self, rounded: f32) -> f32 {
        if self.sharp_card_corners {
            0.0
        } else {
            rounded
        }
    }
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
            color_scheme: ColorScheme::Day0,
            ui_theme: UiTheme::Minimal,
            has_completed_onboarding: false,
            screen_time_enabled: true,
            grid_compare_screen_time: false,
            screen_time_range: ScreenTimeRange::Week,
            screen_time_bucket_mins: 15,
            st_bucket_auto: true,
            clipflow_data_dir: None,
            st_day_fold_away: true,
            st_day_max_cols: 6,
            st_day_merge_mins: 5,
            day_end_hour: 24,
            grid_scroll_step: GridScrollStep::OneDay,
            grid_past_events: MonthPastEvents::Normal,
            month_time_after_title: false,
            month_adjacent_events: MonthAdjacentEvents::Fade,
            month_past_events: MonthPastEvents::Normal,
            month_items_per_day: 0,
            month_sort_order: MonthSortOrder::Time,
            month_title_two_lines: true,
            month_scroll_direction: MonthScrollDirection::Vertical,
            month_dark_days: BTreeSet::new(),
            sharp_card_corners: false,
            card_time_at_bottom: false,
            weather_enabled: false,
            weather_city_name: default_weather_city_name(),
            weather_location_key: default_weather_location_key(),
            weather_lat: default_weather_lat(),
            weather_lon: default_weather_lon(),
            day_icons: BTreeMap::new(),
            auto_check_updates: true,
            skipped_update_version: String::new(),
            last_seen_announcement_version: String::new(),
        }
    }
}

pub fn format_minutes(mins: u16) -> String {
    let clamped = mins.min(MAX_DAY_END_MINS);
    if clamped <= 24 * 60 {
        let h = clamped / 60;
        let m = clamped % 60;
        format!("{h}:{m:02}")
    } else {
        let over = clamped - 24 * 60;
        let h = over / 60;
        let m = over % 60;
        format!("+{h}:{m:02}")
    }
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
