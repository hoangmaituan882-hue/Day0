use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use chrono::{Datelike, Duration, NaiveDate};
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window, div, img, point,
    prelude::FluentBuilder, px, relative, rgb,
};
use gpui_base::spring;
use gpui_component::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{
    AppLang, ScreenTimeRange, ViewMode, format_duration_ms, format_minutes, weekday_short,
};
use day0_core::screen_time::{
    BUCKET_GRANULARITIES, CategoryShare, ClipFlowScreenTimeReader, ScreenTimeBlock,
    ScreenTimeDayData, ScreenTimeDaySummary, discover_clipflow_data_dir, normalize_bucket_mins,
};

use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, MAX_HOUR_HEIGHT, MIN_HOUR_HEIGHT, TIME_GUTTER_W};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, SPRING_REEL, cascade_in, smoothstep};

const VERSION_CHECK_INTERVAL_SECS: f32 = 15.0;

/// Day0 桌面端屏幕时间状态与只读 WAL 缓存层（零帧级 SQL 查询，按 `PRAGMA data_version` 轻量按需更新）。
pub struct ScreenTimeRuntime {
    reader: Option<ClipFlowScreenTimeReader>,
    data_dir: Option<PathBuf>,
    last_version: u64,
    last_version_check: Option<Instant>,
    range_cache_key: Option<(NaiveDate, NaiveDate, u16, u64, AppLang)>,
    days_map: HashMap<NaiveDate, ScreenTimeDayData>,
    summary_cache_key: Option<(NaiveDate, NaiveDate, u64, AppLang)>,
    summaries: HashMap<NaiveDate, ScreenTimeDaySummary>,
    pub inspected: Option<(ScreenTimeBlock, Point<Pixels>)>,
    pub inspected_at: Option<Instant>,
    pub bucket_menu_open: bool,
    pub range_changed_at: Option<Instant>,
}

impl ScreenTimeRuntime {
    pub fn discover_and_open(override_dir: Option<&str>, lang: AppLang) -> Self {
        let mut rt = Self {
            reader: None,
            data_dir: None,
            last_version: 0,
            last_version_check: None,
            range_cache_key: None,
            days_map: HashMap::new(),
            summary_cache_key: None,
            summaries: HashMap::new(),
            inspected: None,
            inspected_at: None,
            bucket_menu_open: false,
            range_changed_at: None,
        };
        rt.reconnect(override_dir, lang);
        rt
    }

    pub fn reconnect(&mut self, override_dir: Option<&str>, lang: AppLang) -> bool {
        self.range_cache_key = None;
        self.summary_cache_key = None;
        self.days_map.clear();
        self.summaries.clear();
        self.reader = None;
        self.data_dir = None;
        self.last_version = 0;

        if let Some(dir) = discover_clipflow_data_dir(override_dir) {
            if let Ok(reader) = ClipFlowScreenTimeReader::open(dir.clone(), lang) {
                self.last_version = reader.data_version();
                self.last_version_check = Some(Instant::now());
                self.data_dir = Some(dir);
                self.reader = Some(reader);
                return true;
            }
        }
        false
    }

    pub fn is_connected(&self) -> bool {
        self.reader.is_some()
    }

    pub fn data_dir_display(&self) -> Option<String> {
        self.data_dir.as_ref().map(|p| p.display().to_string())
    }

    pub fn sync_lang(&mut self, lang: AppLang) {
        if let Some(reader) = &mut self.reader {
            reader.set_lang(lang);
        }
    }

    /// 最多每 15 秒执行一次微秒级 `PRAGMA data_version` 检测，仅当 ClipFlow 写入新会话时失效缓存。
    fn maybe_poll_version(&mut self, force: bool) {
        let Some(reader) = &self.reader else {
            return;
        };
        let due = force
            || self
                .last_version_check
                .is_none_or(|t| t.elapsed().as_secs_f32() >= VERSION_CHECK_INTERVAL_SECS);
        if !due {
            return;
        }
        self.last_version_check = Some(Instant::now());
        let ver = reader.data_version();
        if ver != self.last_version {
            self.last_version = ver;
            self.range_cache_key = None;
            self.summary_cache_key = None;
        }
    }

    pub fn ensure_days_range(
        &mut self,
        start: NaiveDate,
        end: NaiveDate,
        bucket_mins: u16,
        lang: AppLang,
    ) {
        self.sync_lang(lang);
        self.maybe_poll_version(false);
        let Some(reader) = &mut self.reader else {
            return;
        };
        let bucket = normalize_bucket_mins(bucket_mins);
        let key = (start, end, bucket, self.last_version, lang);
        if self.range_cache_key == Some(key) {
            return;
        }
        if let Ok(list) = reader.query_range_days(start, end, bucket) {
            self.days_map.clear();
            for d in list {
                self.days_map.insert(d.date, d);
            }
            self.range_cache_key = Some(key);
        }
    }

    pub fn ensure_summaries_range(&mut self, start: NaiveDate, end: NaiveDate, lang: AppLang) {
        self.sync_lang(lang);
        self.maybe_poll_version(false);
        let Some(reader) = &self.reader else {
            return;
        };
        let key = (start, end, self.last_version, lang);
        if self.summary_cache_key == Some(key) {
            return;
        }
        if let Ok(map) = reader.query_daily_summaries(start, end) {
            self.summaries = map;
            self.summary_cache_key = Some(key);
        }
    }

    pub fn day_data(&self, date: NaiveDate) -> Option<&ScreenTimeDayData> {
        self.days_map.get(&date)
    }

    pub fn day_summary(&self, date: NaiveDate) -> Option<&ScreenTimeDaySummary> {
        self.summaries.get(&date)
    }

    pub fn force_refresh(&mut self) {
        if let Some(reader) = &mut self.reader {
            reader.reload_categories();
        }
        self.maybe_poll_version(true);
        self.range_cache_key = None;
        self.summary_cache_key = None;
    }
}

/// 将 24-bit RGB hex 转为 Hindsight 风格语义配色 `(pastel_bg, hover_bg, accent_bar, border, title_fg)`。
#[inline]
pub fn st_block_colors(color_hex: u32, dark: bool) -> (Hsla, Hsla, Hsla, Hsla, Hsla) {
    let accent: Hsla = rgb(color_hex).into();
    if dark {
        (
            accent.alpha(0.22),
            accent.alpha(0.31),
            accent,
            accent.alpha(0.34),
            Hsla::from(rgb(0xEEF2FA)),
        )
    } else {
        (
            accent.alpha(0.15),
            accent.alpha(0.23),
            accent,
            accent.alpha(0.26),
            Hsla::from(rgb(0x1D222C)),
        )
    }
}

/// 计算包含 `date` 的当周周一（Mon–Sun 周视图统一基线）。
pub fn monday_of_week(date: NaiveDate) -> NaiveDate {
    let offset = date.weekday().num_days_from_monday() as i64;
    date - Duration::days(offset)
}

/// 生成 42 天月视图网格（从当月 1 号所在周一到满 5 或 6 行周日）。
pub fn month_grid_days(year: i32, month: u32) -> (NaiveDate, NaiveDate, Vec<NaiveDate>) {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    let start = monday_of_week(first);
    let next_month_first = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
    };
    let last_of_month = next_month_first - Duration::days(1);
    let days_from_start = (last_of_month - start).num_days() + 1;
    let total_cells = if days_from_start <= 35 { 35 } else { 42 };
    let days: Vec<NaiveDate> = (0..total_cells)
        .map(|i| start + Duration::days(i))
        .collect();
    let end = start + Duration::days(total_cells - 1);
    (start, end, days)
}

fn month_label(month: u32, lang: AppLang) -> String {
    match lang {
        AppLang::Zh | AppLang::Ja => format!("{month}月"),
    }
}

impl Day0App {
    /// 按当前视图模式与日期范围预热只读 WAL 缓存（在 `Day0App::render` 顶部调用，确保顶栏汇总与网格同帧零延迟）。
    pub(crate) fn ensure_active_screen_time_loaded(&mut self) {
        if !self.screen_time.is_connected() {
            return;
        }
        let lang = self.prefs.lang;
        match self.prefs.view_mode {
            ViewMode::ScreenTime => match self.prefs.screen_time_range {
                ScreenTimeRange::Day => {
                    self.screen_time.ensure_days_range(
                        self.anchor_date,
                        self.anchor_date,
                        self.prefs.screen_time_bucket_mins,
                        lang,
                    );
                }
                ScreenTimeRange::Week => {
                    let mon = monday_of_week(self.anchor_date);
                    self.screen_time.ensure_days_range(
                        mon,
                        mon + Duration::days(6),
                        self.prefs.screen_time_bucket_mins,
                        lang,
                    );
                }
                ScreenTimeRange::Month => {
                    let (start, end, _) =
                        month_grid_days(self.anchor_date.year(), self.anchor_date.month());
                    self.screen_time.ensure_summaries_range(start, end, lang);
                }
                ScreenTimeRange::Year => {
                    let y = self.anchor_date.year();
                    let start = NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or(self.anchor_date);
                    let end = NaiveDate::from_ymd_opt(y, 12, 31).unwrap_or(self.anchor_date);
                    self.screen_time.ensure_summaries_range(start, end, lang);
                }
            },
            ViewMode::Grid if self.prefs.grid_compare_screen_time => {
                let count = self.prefs.days_count.clamp(1, 14) as i64;
                let end = self.anchor_date + Duration::days(count - 1);
                self.screen_time.ensure_days_range(
                    self.anchor_date,
                    end,
                    self.prefs.screen_time_bucket_mins,
                    lang,
                );
            }
            _ => {}
        }
    }

    /// 返回屏幕时间模式左上角标题与副标（含当前日/周/月/年累计活跃时长）。
    pub(crate) fn screen_time_header_meta(&self) -> (String, String, bool) {
        let lang = self.prefs.lang;
        let anchor = self.anchor_date;
        match self.prefs.screen_time_range {
            ScreenTimeRange::Day => {
                let title = format!("{}年{}月{}日", anchor.year(), anchor.month(), anchor.day());
                let total_ms = self
                    .screen_time
                    .day_data(anchor)
                    .map(|d| d.total_active_ms)
                    .unwrap_or(0);
                let wd = day0_core::model::weekday_long(anchor, lang);
                let sub = if total_ms > 0 {
                    format!("{wd} · {}", format_duration_ms(total_ms))
                } else {
                    wd.to_string()
                };
                (title, sub, anchor == self.today)
            }
            ScreenTimeRange::Week => {
                let mon = monday_of_week(anchor);
                let sun = mon + Duration::days(6);
                let title = if mon.year() != sun.year() {
                    format!(
                        "{}年{}月{}日 – {}年{}月{}日",
                        mon.year(),
                        mon.month(),
                        mon.day(),
                        sun.year(),
                        sun.month(),
                        sun.day()
                    )
                } else if mon.month() != sun.month() {
                    format!(
                        "{}年{}月{}日 – {}月{}日",
                        mon.year(),
                        mon.month(),
                        mon.day(),
                        sun.month(),
                        sun.day()
                    )
                } else {
                    format!(
                        "{}年{}月{}日 – {}日",
                        mon.year(),
                        mon.month(),
                        mon.day(),
                        sun.day()
                    )
                };
                let total_ms: i64 = (0..7)
                    .filter_map(|i| self.screen_time.day_data(mon + Duration::days(i)))
                    .map(|d| d.total_active_ms)
                    .sum();
                let sub = if total_ms > 0 {
                    format_duration_ms(total_ms)
                } else {
                    UiText::of(lang).st_empty_day.to_string()
                };
                let contains_today = self.today >= mon && self.today <= sun;
                (title, sub, contains_today)
            }
            ScreenTimeRange::Month => {
                let y = anchor.year();
                let m = anchor.month();
                let title = format!("{y}年{m}月");
                let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(anchor);
                let next_m = if m == 12 {
                    NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap_or(anchor)
                } else {
                    NaiveDate::from_ymd_opt(y, m + 1, 1).unwrap_or(anchor)
                };
                let days_in_month = (next_m - first).num_days().max(1);
                let total_ms: i64 = (0..days_in_month)
                    .filter_map(|i| self.screen_time.day_summary(first + Duration::days(i)))
                    .map(|s| s.total_active_ms)
                    .sum();
                let sub = if total_ms > 0 {
                    format_duration_ms(total_ms)
                } else {
                    UiText::of(lang).st_empty_day.to_string()
                };
                let is_this_month = self.today.year() == y && self.today.month() == m;
                (title, sub, is_this_month)
            }
            ScreenTimeRange::Year => {
                let y = anchor.year();
                let title = format!("{y}年");
                let first = NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or(anchor);
                let next_y = NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap_or(anchor);
                let days_in_year = (next_y - first).num_days().max(1);
                let total_ms: i64 = (0..days_in_year)
                    .filter_map(|i| self.screen_time.day_summary(first + Duration::days(i)))
                    .map(|s| s.total_active_ms)
                    .sum();
                let sub = if total_ms > 0 {
                    format_duration_ms(total_ms)
                } else {
                    UiText::of(lang).st_empty_day.to_string()
                };
                (title, sub, self.today.year() == y)
            }
        }
    }

    pub(crate) fn set_screen_time_range(&mut self, range: ScreenTimeRange, cx: &mut Context<Self>) {
        if self.prefs.screen_time_range == range {
            return;
        }
        self.prefs.screen_time_range = range;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.range_changed_at = Some(Instant::now());
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_screen_time_bucket_mins(&mut self, mins: u16, cx: &mut Context<Self>) {
        let norm = normalize_bucket_mins(mins);
        self.prefs.screen_time_bucket_mins = norm;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.inspected = None;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn toggle_grid_compare_screen_time(&mut self, cx: &mut Context<Self>) {
        if !self.screen_time.is_connected() {
            self.screen_time
                .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
        }
        if !self.screen_time.is_connected() {
            self.flash_hint(UiText::of(self.prefs.lang).st_no_clipflow, cx);
            return;
        }
        self.prefs.grid_compare_screen_time = !self.prefs.grid_compare_screen_time;
        if !self.prefs.grid_compare_screen_time {
            self.screen_time.inspected = None;
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn open_screen_time_inspector(
        &mut self,
        block: ScreenTimeBlock,
        anchor: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.span_menu_open = false;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.inspected = Some((block, anchor));
        self.screen_time.inspected_at = Some(Instant::now());
        cx.notify();
    }

    pub(crate) fn close_screen_time_inspector(&mut self, cx: &mut Context<Self>) {
        if self.screen_time.inspected.take().is_some() {
            cx.notify();
        }
    }

    /// 一键将选中的 Hindsight 真实轨迹块转为 Day0 规划日程并打开编辑浮层确认。
    pub(crate) fn convert_st_block_to_event(
        &mut self,
        block: ScreenTimeBlock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = block.suggested_event_title();
        let color = block.suggested_calendar_color();
        let start = block.start_min.min(23 * 60 + 45);
        let end = block.end_min.max(start + 15).min(24 * 60);
        let date = block.date;

        self.screen_time.inspected = None;
        if self.prefs.view_mode == ViewMode::ScreenTime {
            self.prefs.view_mode = ViewMode::Grid;
            self.anchor_date = date;
            self.selected_date = date;
            self.view_mode_changed_at = Some(Instant::now());
            self.store.save_prefs(&self.prefs);
        }
        self.open_new_event(date, start, end, None, window, cx);
        if let Some(draft) = &mut self.draft {
            draft.color = color;
        }
        self.draft_title_input
            .update(cx, |s, cx| s.set_value(title, window, cx));
        cx.notify();
    }

    /// 可复用的 Hindsight 时间块卡片（同时驱动「网格对照右轨」与「屏幕时间日/周视图」）。
    /// - `ribbon_mode = true`（窄列 `< 120px`）：退化为精致圆角彩色律动色带，点击即弹详卡；
    /// - `track_w < 130px`（如宽屏 7 天对照右轨 `~96px`）：紧凑卡（彩条 + 分类名 + 底部一行 1–3 枚真实应用图标）；
    /// - `track_w >= 130px`（日视图 / 3 天对照 / 周轨迹全宽列）：完整 Hindsight 卡（分类名 + 时段 + Top 2–3 真实图标与应用/域名行）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_st_block_card(
        &self,
        block: &ScreenTimeBlock,
        idx: usize,
        col_idx: usize,
        hour_h: f32,
        track_w: f32,
        ribbon_mode: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.prefs.dark_mode;
        let top = (block.start_min as f32 / 60.0) * hour_h + 1.0;
        let raw_h = ((block.end_min.saturating_sub(block.start_min)).max(5) as f32 / 60.0) * hour_h
            - 2.0;
        let height = raw_h.max(if ribbon_mode { 10.0 } else { 18.0 });
        let (bg, bg_hover, bar, border, title_fg) = st_block_colors(block.dominant_color, dark);
        let block_clone = block.clone();
        let id = ("st-blk", col_idx * 1000 + idx);

        if ribbon_mode {
            return div()
                .id(id)
                .absolute()
                .top(px(top))
                .left(px(2.0))
                .right(px(2.0))
                .h(px(height))
                .rounded(px(999.0))
                .bg(bar.alpha(if dark { 0.78 } else { 0.72 }))
                .hover(|s| s.bg(bar))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_screen_time_inspector(block_clone.clone(), ev.position, cx);
                    }),
                )
                .into_any_element();
        }

        let compact = track_w < 130.0;
        let time_range = format!(
            "{}–{}",
            format_minutes(block.start_min),
            format_minutes(block.end_min)
        );
        let max_app_rows = if height >= 94.0 {
            3usize
        } else if height >= 70.0 {
            2
        } else if height >= 50.0 {
            1
        } else {
            0
        };

        div()
            .id(id)
            .absolute()
            .top(px(top))
            .left(px(2.5))
            .right(px(2.5))
            .h(px(height))
            .rounded(px(6.5))
            .bg(bg)
            .border_1()
            .border_color(border)
            .hover(|s| s.bg(bg_hover))
            .cursor_pointer()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_screen_time_inspector(block_clone.clone(), ev.position, cx);
                }),
            )
            // 左侧 2.5px 圆角分类竖条（与 Day0 Classic 卡片与 Hindsight 完全一致）
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .bottom(px(3.0))
                    .left(px(3.0))
                    .w(px(2.5))
                    .rounded(px(999.0))
                    .bg(bar),
            )
            .child(
                v_flex()
                    .w_full()
                    .h_full()
                    .pl(px(9.0))
                    .pr(px(5.0))
                    .py(px(if height < 26.0 { 1.5 } else { 3.5 }))
                    .gap(px(1.5))
                    .overflow_hidden()
                    // 1. 主分类标题
                    .child(
                        div()
                            .text_size(px(if compact { 10.5 } else { 11.5 }))
                            .line_height(px(if compact { 13.5 } else { 14.5 }))
                            .font_semibold()
                            .text_color(title_fg)
                            .truncate()
                            .child(block.dominant_cat_name.clone()),
                    )
                    // 2. 时段行（高度充足时显示）
                    .when(height >= 34.0, |el| {
                        el.child(
                            div()
                                .text_size(px(9.5))
                                .line_height(px(12.0))
                                .text_color(pal.text_secondary)
                                .truncate()
                                .child(time_range),
                        )
                    })
                    // 3a. 紧凑对照模式（宽屏 7 天约 96px）：底部一行展示 1–3 枚真实应用小图标，零拥挤
                    .when(compact && height >= 48.0 && !block.apps.is_empty(), |el| {
                        el.child(
                            h_flex()
                                .mt(px(2.0))
                                .items_center()
                                .gap(px(4.0))
                                .children(block.apps.iter().take(3).map(|app| {
                                    render_mini_app_icon(app.icon_path.as_ref(), app.category_color, 13.5)
                                })),
                        )
                    })
                    // 3b. 完整 Hindsight 卡片（日视图 / 3天对照 / 周轨迹全宽列）：图标 + 应用/域名明细行
                    .when(!compact && max_app_rows > 0 && !block.apps.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .mt(px(2.0))
                                .gap(px(2.0))
                                .children(block.apps.iter().take(max_app_rows).map(|app| {
                                    let label = if app.is_browser {
                                        app.domains
                                            .first()
                                            .map(|d| d.domain.clone())
                                            .unwrap_or_else(|| app.display_name.clone())
                                    } else {
                                        app.display_name.clone()
                                    };
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap(px(4.5))
                                        .min_w_0()
                                        .child(render_mini_app_icon(
                                            app.icon_path.as_ref(),
                                            app.category_color,
                                            12.5,
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(10.5))
                                                .line_height(px(13.5))
                                                .text_color(title_fg.alpha(0.86))
                                                .truncate()
                                                .child(label),
                                        )
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// 顶栏「屏幕时间」专属模式（完全复刻 Hindsight 日 / 周 / 月 / 年四视图，且日/周 100% 复用 Day0 统一时间轴视觉）。
    pub(crate) fn render_screen_time_view(
        &mut self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);

        let reveal_op = if reduce {
            1.0_f32
        } else {
            let t_mode = self
                .view_mode_changed_at
                .map(|t| t.elapsed().as_secs_f32())
                .filter(|&e| e < 0.22);
            let t_range = self
                .screen_time
                .range_changed_at
                .map(|t| t.elapsed().as_secs_f32())
                .filter(|&e| e < 0.22);
            match (t_mode, t_range) {
                (Some(a), Some(b)) => {
                    window.request_animation_frame();
                    0.30 + 0.70 * smoothstep(0.0, 0.20, a.min(b))
                }
                (Some(e), None) | (None, Some(e)) => {
                    window.request_animation_frame();
                    0.30 + 0.70 * smoothstep(0.0, 0.20, e)
                }
                (None, None) => {
                    self.view_mode_changed_at = None;
                    self.screen_time.range_changed_at = None;
                    1.0
                }
            }
        };

        if !self.screen_time.is_connected() {
            return v_flex()
                .flex_1()
                .h_full()
                .bg(pal.bg_window)
                .items_center()
                .justify_center()
                .gap_3()
                .opacity(reveal_op)
                .child(
                    div()
                        .w(px(48.0))
                        .h(px(48.0))
                        .rounded(px(14.0))
                        .bg(pal.bg_pill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Activity)
                                .size(px(22.0))
                                .text_color(pal.text_muted),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(pal.text_primary)
                        .child(txt.st_no_clipflow),
                )
                .child(
                    div()
                        .id("st-redetect-btn")
                        .px_3p5()
                        .h(px(30.0))
                        .rounded(px(999.0))
                        .bg(pal.today_badge_bg)
                        .hover(|s| s.bg(pal.today_badge_bg.alpha(0.90)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_semibold()
                        .text_color(gpui::white())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.screen_time.reconnect(
                                this.prefs.clipflow_data_dir.as_deref(),
                                this.prefs.lang,
                            );
                            cx.notify();
                        }))
                        .child(txt.st_redetect),
                )
                .into_any_element();
        }

        match self.prefs.screen_time_range {
            ScreenTimeRange::Day => self.render_st_timeline(1, reveal_op, pal, window, cx),
            ScreenTimeRange::Week => self.render_st_timeline(7, reveal_op, pal, window, cx),
            ScreenTimeRange::Month => self.render_st_month(reveal_op, pal, window, cx),
            ScreenTimeRange::Year => self.render_st_year(reveal_op, pal, window, cx),
        }
    }

    /// 屏幕时间「日 / 周」视图：100% 复用 Day0 统一时间轴视觉（同一时间槽、红线红胶囊、列头样式与 Ctrl+滚轮密度弹簧）。
    fn render_st_timeline(
        &mut self,
        day_count: usize,
        reveal_op: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let lang = self.prefs.lang;
        let start = if day_count == 7 {
            monday_of_week(self.anchor_date)
        } else {
            self.anchor_date
        };
        let days: Vec<NaiveDate> = (0..day_count)
            .map(|i| start + Duration::days(i as i64))
            .collect();
        let end = *days.last().unwrap_or(&start);
        self.screen_time.ensure_days_range(
            start,
            end,
            self.prefs.screen_time_bucket_mins,
            lang,
        );

        // 复用主网格同一套平滑密度弹簧与指针锚定滚动
        let hour_h = if reduce {
            self.prefs.hour_height
        } else {
            spring(
                "day0-grid-hour-h",
                self.prefs.hour_height,
                SPRING_CONTROL,
                window,
                cx,
            )
            .clamp(MIN_HOUR_HEIGHT - 8.0, MAX_HOUR_HEIGHT + 12.0)
        };
        let density_animating = !reduce && (hour_h - self.prefs.hour_height).abs() > 0.08;
        let prev_h = self.rendered_hour_h;
        if (hour_h - prev_h).abs() > 0.02 && prev_h > 10.0 {
            let vp_h = f32::from(self.grid_viewport_bounds.get().size.height);
            if vp_h > 40.0 {
                let cur = self.grid_scroll.offset();
                let scroll_top = (-f32::from(cur.y)).max(0.0);
                let anchor_y = self
                    .zoom_anchor_y
                    .unwrap_or_else(|| (scroll_top / 160.0).clamp(0.0, 1.0) * (vp_h * 0.42));
                let anchor_hour = (scroll_top + anchor_y) / prev_h;
                let max_scroll = (hour_h * 24.0 - vp_h).max(0.0);
                let next_top = (anchor_hour * hour_h - anchor_y).clamp(0.0, max_scroll);
                if (next_top - scroll_top).abs() > 0.1 {
                    self.grid_scroll.set_offset(point(cur.x, px(-next_top)));
                }
            }
        }
        if !density_animating {
            self.zoom_anchor_y = None;
        }
        self.rendered_hour_h = hour_h;

        let total_grid_h = hour_h * 24.0;
        let now_top = (self.now_mins as f32 / 60.0) * hour_h;
        let content_w = f32::from(self.grid_content_bounds.get().size.width).max(320.0);
        let col_w = content_w / day_count as f32;
        let zoom_hud_overlay = self.render_zoom_hud_overlay(pal, window, cx);

        let per_day: Vec<(NaiveDate, i64, Vec<ScreenTimeBlock>)> = days
            .iter()
            .map(|&d| match self.screen_time.day_data(d) {
                Some(dd) => (d, dd.total_active_ms, dd.blocks.clone()),
                None => (d, 0, Vec::new()),
            })
            .collect();

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .on_pinch(cx.listener(Self::handle_calendar_pinch))
            // 1. 统一 Day0 风格日期列头 + Hindsight 每日活跃总时长副行
            .child(
                h_flex()
                    .w_full()
                    .h(px(48.0))
                    .items_center()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .child(div().w(px(TIME_GUTTER_W)).flex_shrink_0())
                    .child(
                        h_flex()
                            .flex_1()
                            .h_full()
                            .children(per_day.iter().enumerate().map(|(idx, (day, total_ms, _))| {
                                let day = *day;
                                let is_today = day == self.today;
                                let is_selected = day == self.selected_date && !is_today;
                                let dur_str = if *total_ms > 0 {
                                    format_duration_ms(*total_ms)
                                } else {
                                    "—".to_string()
                                };
                                div()
                                    .id(("st-day-hdr", idx))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(2.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_date = day;
                                        if day_count == 7 {
                                            this.anchor_date = day;
                                            this.set_screen_time_range(ScreenTimeRange::Day, cx);
                                        } else {
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .justify_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .w(px(22.0))
                                                    .h(px(22.0))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .bg(if is_today {
                                                        pal.today_badge_bg
                                                    } else if is_selected {
                                                        pal.bg_pill
                                                    } else {
                                                        gpui::transparent_black()
                                                    })
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(if is_today {
                                                        pal.today_badge_fg
                                                    } else {
                                                        pal.text_primary
                                                    })
                                                    .child(format!("{}", day.day())),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(if is_today {
                                                        pal.today_badge_bg
                                                    } else {
                                                        pal.text_secondary
                                                    })
                                                    .child(weekday_short(day, lang)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_medium()
                                            .text_color(pal.text_muted)
                                            .child(dur_str),
                                    )
                            })),
                    ),
            )
            // 2. 可滚动 24 小时时间轴（复用 Day0 `render_time_gutter`、整点网格线与鲜红时刻线）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.grid_viewport_bounds.overlay())
                    .child(
                        div()
                            .id("st-grid-scroll")
                            .size_full()
                            .track_scroll(&self.grid_scroll)
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(total_grid_h))
                                    .flex()
                                    .on_scroll(cx.listener(Self::handle_calendar_scroll))
                                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
                                    .child(self.render_time_gutter(hour_h, now_top, None, pal))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .h_full()
                                            .min_w_0()
                                            .flex()
                                            .child(self.grid_content_bounds.overlay())
                                            .children(per_day.into_iter().enumerate().map(
                                                |(col_idx, (day, _, blocks))| {
                                                    let is_today = day == self.today;
                                                    div()
                                                        .id(("st-col", col_idx))
                                                        .relative()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .h_full()
                                                        .when(col_idx > 0, |el| {
                                                            el.border_l_1()
                                                                .border_color(pal.grid_line)
                                                        })
                                                        .children((0..24).map(|h| {
                                                            div()
                                                                .absolute()
                                                                .top(px(h as f32 * hour_h))
                                                                .left_0()
                                                                .right_0()
                                                                .h(px(hour_h))
                                                                .border_b_1()
                                                                .border_color(pal.grid_line)
                                                        }))
                                                        .when(is_today, |el| {
                                                            el.child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(now_top - 1.0))
                                                                    .left_0()
                                                                    .right_0()
                                                                    .h(px(2.0))
                                                                    .bg(pal.now_red),
                                                            )
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(now_top - 3.5))
                                                                    .left(px(-3.5))
                                                                    .w(px(7.0))
                                                                    .h(px(7.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(pal.now_red),
                                                            )
                                                        })
                                                        .children(blocks.iter().enumerate().map(
                                                            |(b_idx, blk)| {
                                                                self.render_st_block_card(
                                                                    blk, b_idx, col_idx, hour_h,
                                                                    col_w, false, pal, cx,
                                                                )
                                                            },
                                                        ))
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .when_some(zoom_hud_overlay, |el, hud| el.child(hud)),
            )
            .into_any_element()
    }

    /// 屏幕时间「月视图」：1:1 复刻 Hindsight 视频 `t_7.2` 帧（Top 4 分类竖色条 + 耗时 + 格底分段彩色比例条，点日潜入日视图）。
    fn render_st_month(
        &mut self,
        reveal_op: f32,
        pal: Day0Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let year = self.anchor_date.year();
        let month = self.anchor_date.month();
        let (start, end, grid_days) = month_grid_days(year, month);
        self.screen_time.ensure_summaries_range(start, end, lang);

        let weeks_count = grid_days.len() / 7;
        let mut rows: Vec<Vec<(NaiveDate, Option<ScreenTimeDaySummary>)>> =
            Vec::with_capacity(weeks_count);
        for w in 0..weeks_count {
            let mut row = Vec::with_capacity(7);
            for c in 0..7 {
                let d = grid_days[w * 7 + c];
                let sum = self.screen_time.day_summary(d).cloned();
                row.push((d, sum));
            }
            rows.push(row);
        }

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .child(
                h_flex()
                    .w_full()
                    .h(px(30.0))
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .children(txt.mini_weekdays.into_iter().map(|wd| {
                        div()
                            .flex_1()
                            .h_full()
                            .pr_2p5()
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child(wd)
                    })),
            )
            // 月历网格（等高 5 或 6 行铺满视口）
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .children(rows.into_iter().enumerate().map(|(r_idx, row)| {
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .when(r_idx > 0, |el| el.border_t_1().border_color(pal.grid_line))
                            .children(row.into_iter().enumerate().map(|(c_idx, (day, sum))| {
                                let in_month = day.month() == month;
                                let is_today = day == self.today;
                                let day_label = if day.day() == 1 {
                                    format!("{} {}", month_label(day.month(), lang), day.day())
                                } else {
                                    format!("{}", day.day())
                                };
                                let top_cats: Vec<CategoryShare> = sum
                                    .as_ref()
                                    .map(|s| s.categories.iter().take(4).cloned().collect())
                                    .unwrap_or_default();
                                let all_cats: Vec<CategoryShare> = sum
                                    .as_ref()
                                    .map(|s| s.categories.clone())
                                    .unwrap_or_default();
                                let total_ms = sum.as_ref().map(|s| s.total_active_ms).unwrap_or(0);

                                v_flex()
                                    .id(("st-month-cell", r_idx * 7 + c_idx))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px_2()
                                    .py_1p5()
                                    .justify_between()
                                    .when(c_idx > 0, |el| {
                                        el.border_l_1().border_color(pal.grid_line)
                                    })
                                    .when(!in_month, |el| el.opacity(0.42))
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.anchor_date = day;
                                        this.selected_date = day;
                                        this.set_screen_time_range(ScreenTimeRange::Day, cx);
                                    }))
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap(px(3.0))
                                            // 右上角日期号（今日珊瑚橙圆标）
                                            .child(
                                                h_flex().w_full().justify_end().child(
                                                    div()
                                                        .min_w(px(21.0))
                                                        .h(px(21.0))
                                                        .px(px(if day.day() == 1 { 5.0 } else { 0.0 }))
                                                        .rounded(px(999.0))
                                                        .bg(if is_today {
                                                            pal.today_badge_bg
                                                        } else {
                                                            gpui::transparent_black()
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(if is_today {
                                                            pal.today_badge_fg
                                                        } else {
                                                            pal.text_primary
                                                        })
                                                        .child(day_label),
                                                ),
                                            )
                                            // Top 4 分类行（左侧 2.5px 竖色条 + 分类名 + 右对齐等宽耗时）
                                            .child(
                                                v_flex()
                                                    .w_full()
                                                    .gap(px(2.5))
                                                    .children(top_cats.into_iter().map(|cat| {
                                                        h_flex()
                                                            .w_full()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(4.0))
                                                            .min_w_0()
                                                            .child(
                                                                h_flex()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .items_center()
                                                                    .gap(px(4.5))
                                                                    .child(
                                                                        div()
                                                                            .w(px(2.5))
                                                                            .h(px(10.5))
                                                                            .rounded(px(999.0))
                                                                            .bg(rgb(cat.color_hex))
                                                                            .flex_shrink_0(),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .text_size(px(10.5))
                                                                            .text_color(
                                                                                pal.text_primary,
                                                                            )
                                                                            .truncate()
                                                                            .child(cat.name),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_size(px(10.0))
                                                                    .text_color(pal.text_muted)
                                                                    .child(format_duration_ms(
                                                                        cat.duration_ms,
                                                                    )),
                                                            )
                                                    })),
                                            ),
                                    )
                                    // 格底 Hindsight 分段彩色占比胶囊条
                                    .child(render_category_proportion_bar(
                                        &all_cats, total_ms, 4.0, pal,
                                    ))
                            }))
                    })),
            )
            .into_any_element()
    }

    /// 屏幕时间「年视图」：4×3 十二月极简热力卡（按主导分类着色 + 月底分段占比条，点月进月视图、点日进日视图）。
    fn render_st_year(
        &mut self,
        reveal_op: f32,
        pal: Day0Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let year = self.anchor_date.year();
        let y_start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        let y_end = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        self.screen_time.ensure_summaries_range(y_start, y_end, lang);

        // 预先聚合每月总时长与分类占比（内存毫秒级完成）
        struct MonthCardModel {
            month: u32,
            total_ms: i64,
            categories: Vec<CategoryShare>,
            leading_blanks: usize,
            days_in_month: u32,
            day_cells: Vec<(NaiveDate, Option<(u32, i64)>)>,
        }

        let mut months = Vec::with_capacity(12);
        for m in 1..=12u32 {
            let first = NaiveDate::from_ymd_opt(year, m, 1).unwrap();
            let next_m = if m == 12 {
                NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(year, m + 1, 1).unwrap()
            };
            let days_in_month = (next_m - first).num_days() as u32;
            let leading_blanks = first.weekday().num_days_from_monday() as usize;

            let mut total_ms: i64 = 0;
            let mut cat_acc: HashMap<String, (String, u32, i64)> = HashMap::new();
            let mut day_cells = Vec::with_capacity(days_in_month as usize);

            for d_num in 1..=days_in_month {
                let d = NaiveDate::from_ymd_opt(year, m, d_num).unwrap();
                if let Some(sum) = self.screen_time.day_summary(d) {
                    total_ms += sum.total_active_ms;
                    for c in &sum.categories {
                        cat_acc
                            .entry(c.category_id.clone())
                            .or_insert_with(|| (c.name.clone(), c.color_hex, 0))
                            .2 += c.duration_ms;
                    }
                    let dom = sum
                        .dominant_color()
                        .map(|col| (col, sum.total_active_ms));
                    day_cells.push((d, dom));
                } else {
                    day_cells.push((d, None));
                }
            }

            let mut categories: Vec<CategoryShare> = cat_acc
                .into_iter()
                .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                    category_id,
                    name,
                    color_hex,
                    duration_ms,
                })
                .collect();
            categories.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));

            months.push(MonthCardModel {
                month: m,
                total_ms,
                categories,
                leading_blanks,
                days_in_month,
                day_cells,
            });
        }

        div()
            .id("st-year-scroll")
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .overflow_y_scrollbar()
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(1180.0))
                    .mx_auto()
                    .px_6()
                    .py_5()
                    .gap_4()
                    .children((0..3usize).map(|row_i| {
                        h_flex().w_full().gap_4().children((0..4usize).map(|col_i| {
                            let m_idx = row_i * 4 + col_i;
                            let mc = &months[m_idx];
                            let m_num = mc.month;
                            let first_day = NaiveDate::from_ymd_opt(year, m_num, 1).unwrap();
                            let dur_str = if mc.total_ms > 0 {
                                format_duration_ms(mc.total_ms)
                            } else {
                                "—".to_string()
                            };

                            // 构建 6×7 微型日历热力矩阵
                            let mut grid_rows = Vec::with_capacity(6);
                            for r in 0..6usize {
                                let mut cells = Vec::with_capacity(7);
                                for c in 0..7usize {
                                    let slot = r * 7 + c;
                                    if slot < mc.leading_blanks
                                        || slot >= mc.leading_blanks + mc.days_in_month as usize
                                    {
                                        cells.push(
                                            div().flex_1().h(px(16.0)).into_any_element(),
                                        );
                                    } else {
                                        let (d, dom) = mc.day_cells[slot - mc.leading_blanks];
                                        let is_today = d == self.today;
                                        let fill = match dom {
                                            Some((col, ms)) => {
                                                // 按当日活跃小时（0..10h）映射透明度层次
                                                let hours = (ms as f32 / 3_600_000.0).clamp(0.2, 10.0);
                                                let a = (0.24 + (hours / 10.0) * 0.68).clamp(0.24, 0.92);
                                                Hsla::from(rgb(col)).alpha(a)
                                            }
                                            None => pal.bg_pill.alpha(if dark { 0.55 } else { 0.72 }),
                                        };
                                        cells.push(
                                            div()
                                                .id(("st-yr-d", m_idx * 40 + slot))
                                                .flex_1()
                                                .h(px(16.0))
                                                .rounded(px(4.0))
                                                .bg(fill)
                                                .when(is_today, |el| {
                                                    el.border_1()
                                                        .border_color(pal.today_badge_bg)
                                                })
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(8.5))
                                                .text_color(if dom.is_some() {
                                                    if dark {
                                                        gpui::white().alpha(0.90)
                                                    } else {
                                                        pal.text_primary.alpha(0.85)
                                                    }
                                                } else {
                                                    pal.text_muted.alpha(0.70)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.anchor_date = d;
                                                    this.selected_date = d;
                                                    this.set_screen_time_range(
                                                        ScreenTimeRange::Day,
                                                        cx,
                                                    );
                                                }))
                                                .child(format!("{}", d.day()))
                                                .into_any_element(),
                                        );
                                    }
                                }
                                grid_rows.push(h_flex().w_full().gap(px(3.0)).children(cells));
                            }

                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .p_3p5()
                                .rounded(px(14.0))
                                .bg(pal.bg_elevated)
                                .border_1()
                                .border_color(pal.border)
                                .gap_2p5()
                                // 月份头（点击进入月视图）
                                .child(
                                    h_flex()
                                        .id(("st-yr-m", m_idx))
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.anchor_date = first_day;
                                            this.selected_date = first_day;
                                            this.set_screen_time_range(
                                                ScreenTimeRange::Month,
                                                cx,
                                            );
                                        }))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_bold()
                                                .text_color(pal.text_primary)
                                                .child(month_label(m_num, lang)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_muted)
                                                .child(dur_str),
                                        ),
                                )
                                // 每日热力网格
                                .child(v_flex().w_full().gap(px(3.0)).children(grid_rows))
                                // 月度底部分段彩色占比条
                                .child(render_category_proportion_bar(
                                    &mc.categories,
                                    mc.total_ms,
                                    4.5,
                                    pal,
                                ))
                        }))
                    })),
            )
            .into_any_element()
    }

    /// 复刻 Hindsight 视频 `frame_1 / frame_2` 的磨砂详情浮卡（支持点击轨迹块弹出，含分类占比条、应用/子域名明细与「转为日程」）。
    pub(crate) fn render_screen_time_popover(
        &self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (block, anchor) = self.screen_time.inspected.clone()?;
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);

        let open_t = if reduce {
            1.0_f32
        } else {
            spring("day0-st-popover-open", 1.0_f32, SPRING_REEL, window, cx).clamp(0.0, 1.0)
        };
        let elapsed = self
            .screen_time
            .inspected_at
            .map(|t| t.elapsed().as_secs_f32());
        if !reduce && elapsed.is_some_and(|e| e < 0.42) {
            window.request_animation_frame();
        }

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(600.0);
        let vp_h = f32::from(vp.height).max(460.0);
        let pop_w = 312.0_f32;
        let est_h = (138.0 + block.apps.len().min(6) as f32 * 40.0).min(420.0);
        let ax = f32::from(anchor.x);
        let ay = f32::from(anchor.y);
        let left = if ax + 18.0 + pop_w <= vp_w - 14.0 {
            ax + 18.0
        } else {
            (ax - pop_w - 18.0).max(14.0)
        };
        let top = (ay - est_h * 0.32).clamp(64.0, (vp_h - est_h - 18.0).max(64.0));
        let slide_y = if reduce { 0.0 } else { (1.0 - open_t) * 8.0 };

        let date_str = match lang {
            AppLang::Zh => format!("{}/{}", block.date.month(), block.date.day()),
            AppLang::Ja => format!("{}/{}", block.date.month(), block.date.day()),
        };
        let subtitle = format!(
            "{} {}–{} · {} {}",
            date_str,
            format_minutes(block.start_min),
            format_minutes(block.end_min),
            txt.st_active_prefix,
            format_duration_ms(block.active_ms),
        );
        let convert_block = block.clone();
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.03, 6.0, reduce);
        let (l_y, l_o) = cascade_in(elapsed, 1, 0.035, 8.0, reduce);

        Some(
            div()
                .id("st-popover-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_screen_time_inspector(cx);
                    }),
                )
                .child(
                    v_flex()
                        .id("st-popover-card")
                        .absolute()
                        .left(px(left))
                        .top(px(top + slide_y))
                        .w(px(pop_w))
                        .rounded(px(16.0))
                        .bg(if dark {
                            Hsla::from(rgb(0x1E2028)).alpha(0.96)
                        } else {
                            gpui::white().alpha(0.96)
                        })
                        .border_1()
                        .border_color(if dark {
                            gpui::white().alpha(0.11)
                        } else {
                            gpui::black().alpha(0.09)
                        })
                        .shadow_xl()
                        .opacity(smoothstep(0.0, 0.78, open_t))
                        .p_4()
                        .gap_3()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        // 1. 顶部主分类名 + 来源标签 + 活跃时长
                        .child(
                            v_flex()
                                .relative()
                                .top(px(h_y))
                                .opacity(h_o)
                                .gap_1()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .w(px(8.0))
                                                        .h(px(8.0))
                                                        .rounded(px(999.0))
                                                        .bg(rgb(block.dominant_color)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(15.5))
                                                        .font_bold()
                                                        .text_color(pal.text_primary)
                                                        .child(block.dominant_cat_name.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(1.5))
                                                .rounded(px(999.0))
                                                .bg(pal.bg_pill)
                                                .text_size(px(10.0))
                                                .font_medium()
                                                .text_color(pal.text_muted)
                                                .child("ClipFlow"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(pal.text_secondary)
                                        .child(subtitle),
                                )
                                .child(
                                    div().pt_1p5().child(render_category_proportion_bar(
                                        &block.categories,
                                        block.active_ms,
                                        5.5,
                                        pal,
                                    )),
                                ),
                        )
                        // 2. 应用与浏览器子域名耗时明细（1:1 复刻 Hindsight 详卡列表）
                        .child(
                            div()
                                .id("st-popover-apps-scroll")
                                .relative()
                                .top(px(l_y))
                                .opacity(l_o)
                                .w_full()
                                .max_h(px(264.0))
                                .overflow_y_scrollbar()
                                .child(
                                    v_flex().w_full().gap_2().children(
                                        block.apps.iter().take(12).map(|app| {
                                            v_flex()
                                                .w_full()
                                                .gap_1()
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_2()
                                                        .child(
                                                            h_flex()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .items_center()
                                                                .gap_2p5()
                                                                .child(render_mini_app_icon(
                                                                    app.icon_path.as_ref(),
                                                                    app.category_color,
                                                                    20.0,
                                                                ))
                                                                .child(
                                                                    v_flex()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .child(
                                                                            div()
                                                                                .text_xs()
                                                                                .font_semibold()
                                                                                .text_color(
                                                                                    pal.text_primary,
                                                                                )
                                                                                .truncate()
                                                                                .child(
                                                                                    app.display_name
                                                                                        .clone(),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            h_flex()
                                                                                .items_center()
                                                                                .gap(px(4.0))
                                                                                .child(
                                                                                    div()
                                                                                        .w(px(5.5))
                                                                                        .h(px(5.5))
                                                                                        .rounded(px(999.0))
                                                                                        .bg(rgb(
                                                                                            app.category_color,
                                                                                        )),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .text_size(px(
                                                                                            10.0,
                                                                                        ))
                                                                                        .text_color(
                                                                                            pal.text_muted,
                                                                                        )
                                                                                        .child(
                                                                                            app.category_name
                                                                                                .clone(),
                                                                                        ),
                                                                                ),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .text_xs()
                                                                .font_medium()
                                                                .text_color(pal.text_secondary)
                                                                .child(format_duration_ms(
                                                                    app.duration_ms,
                                                                )),
                                                        ),
                                                )
                                                // 浏览器子域名明细（如 x.com 9m / docs.google.com 14s）
                                                .when(
                                                    app.is_browser && !app.domains.is_empty(),
                                                    |el| {
                                                        el.child(
                                                            v_flex()
                                                                .pl(px(28.0))
                                                                .gap(px(3.0))
                                                                .children(
                                                                    app.domains.iter().take(5).map(
                                                                        |dom| {
                                                                            h_flex()
                                                                                .w_full()
                                                                                .items_center()
                                                                                .justify_between()
                                                                                .gap_2()
                                                                                .child(
                                                                                    h_flex()
                                                                                        .flex_1()
                                                                                        .min_w_0()
                                                                                        .items_center()
                                                                                        .gap(px(5.0))
                                                                                        .child(
                                                                                            Icon::new(
                                                                                                IconName::Globe,
                                                                                            )
                                                                                            .size(px(11.0))
                                                                                            .text_color(
                                                                                                pal.text_muted,
                                                                                            ),
                                                                                        )
                                                                                        .child(
                                                                                            div()
                                                                                                .flex_1()
                                                                                                .min_w_0()
                                                                                                .text_size(px(
                                                                                                    11.0,
                                                                                                ))
                                                                                                .text_color(
                                                                                                    pal.text_secondary,
                                                                                                )
                                                                                                .truncate()
                                                                                                .child(
                                                                                                    dom.domain
                                                                                                        .clone(),
                                                                                                ),
                                                                                        ),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .text_size(px(
                                                                                            10.5,
                                                                                        ))
                                                                                        .text_color(
                                                                                            pal.text_muted,
                                                                                        )
                                                                                        .child(
                                                                                            format_duration_ms(
                                                                                                dom.duration_ms,
                                                                                            ),
                                                                                        ),
                                                                                )
                                                                        },
                                                                    ),
                                                                ),
                                                        )
                                                    },
                                                )
                                        }),
                                    ),
                                ),
                        )
                        // 3. 底部一键「转为日程」闭环按钮
                        .child(
                            h_flex()
                                .w_full()
                                .pt_2()
                                .border_t_1()
                                .border_color(pal.grid_line)
                                .justify_end()
                                .child(
                                    h_flex()
                                        .id("st-popover-convert")
                                        .h(px(28.0))
                                        .px_3()
                                        .rounded(px(8.0))
                                        .bg(pal.today_badge_bg.alpha(if dark { 0.20 } else { 0.12 }))
                                        .border_1()
                                        .border_color(pal.today_badge_bg.alpha(0.38))
                                        .hover(|s| {
                                            s.bg(pal.today_badge_bg
                                                .alpha(if dark { 0.28 } else { 0.18 }))
                                        })
                                        .cursor_pointer()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(pal.today_badge_bg)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.convert_st_block_to_event(
                                                convert_block.clone(),
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(
                                            Icon::new(IconName::CalendarPlus)
                                                .size(px(12.5))
                                                .text_color(pal.today_badge_bg),
                                        )
                                        .child(txt.st_convert_to_event),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// 屏幕时间分桶粒度浮出选择菜单（`5m / 15m / 30m / 1h`），复用 `SPRING_CONTROL` 丝滑入场。
    pub(crate) fn render_st_bucket_menu(
        &self,
        open_t: f32,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - open_t.clamp(0.0, 1.0)) * -8.0
        };
        let opacity = if reduce {
            if self.screen_time.bucket_menu_open {
                1.0
            } else {
                0.0
            }
        } else {
            smoothstep(0.0, 0.85, open_t.clamp(0.0, 1.0))
        };
        div()
            .id("st-bucket-backdrop")
            .absolute()
            .inset_0()
            .when(self.screen_time.bucket_menu_open, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.screen_time.bucket_menu_open = false;
                        cx.notify();
                    }),
                )
            })
            .child(
                v_flex()
                    .id("st-bucket-menu")
                    .absolute()
                    .top(px(86.0 + slide_y))
                    .right(px(126.0))
                    .w(px(90.0))
                    .p(px(5.0))
                    .rounded(px(13.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .shadow_lg()
                    .opacity(opacity)
                    .gap(px(2.0))
                    .when(self.screen_time.bucket_menu_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .children(BUCKET_GRANULARITIES.into_iter().map(|m| {
                        let active = self.prefs.screen_time_bucket_mins == m;
                        let lbl = if m >= 60 {
                            "1 h".to_string()
                        } else {
                            format!("{m} min")
                        };
                        div()
                            .id(("st-bucket-opt", m as usize))
                            .h(px(26.0))
                            .px_2p5()
                            .rounded(px(7.5))
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.bg(pal.bg_hover))
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_screen_time_bucket_mins(m, cx);
                            }))
                            .child(lbl)
                            .when(active, |el| {
                                el.child(
                                    Icon::new(IconName::Check)
                                        .size(px(12.0))
                                        .text_color(pal.today_badge_bg),
                                )
                            })
                    })),
            )
    }
}

/// 渲染 Hindsight 标志性水平分段彩色占比进度条（月视图格底 / 年视图月底 / 详情卡顶部共用）。
fn render_category_proportion_bar(
    categories: &[CategoryShare],
    total_ms: i64,
    height_px: f32,
    pal: Day0Palette,
) -> AnyElement {
    if total_ms <= 0 || categories.is_empty() {
        return div()
            .w_full()
            .h(px(height_px))
            .rounded(px(999.0))
            .bg(pal.grid_line.alpha(0.45))
            .into_any_element();
    }
    let visible: Vec<&CategoryShare> = categories
        .iter()
        .filter(|c| (c.duration_ms as f64 / total_ms as f64) >= 0.025)
        .take(5)
        .collect();
    let vis_sum: i64 = visible.iter().map(|c| c.duration_ms).sum::<i64>().max(1);
    h_flex()
        .w_full()
        .h(px(height_px))
        .gap(px(2.0))
        .children(visible.into_iter().map(|c| {
            let pct = (c.duration_ms as f32 / vis_sum as f32).clamp(0.04, 1.0);
            div()
                .w(relative(pct))
                .h_full()
                .rounded(px(999.0))
                .bg(rgb(c.color_hex))
        }))
        .into_any_element()
}

/// 渲染真实 ClipFlow 应用 PNG 图标（直接从 `<ClipFlowDataDir>/app-icons/*.png` 懒加载），无图标时退回柔和色点。
fn render_mini_app_icon(path: Option<&PathBuf>, fallback_color: u32, size_px: f32) -> AnyElement {
    if let Some(p) = path {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px((size_px * 0.24).clamp(2.5, 5.0)))
            .overflow_hidden()
            .flex_shrink_0()
            .child(img(p.clone()).w(px(size_px)).h(px(size_px)))
            .into_any_element();
    }
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px(999.0))
        .bg(Hsla::from(rgb(fallback_color)).alpha(0.32))
        .border_1()
        .border_color(Hsla::from(rgb(fallback_color)).alpha(0.60))
        .flex_shrink_0()
        .into_any_element()
}
