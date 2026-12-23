use std::collections::HashSet;
use std::time::{Duration as StdDuration, Instant};

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, PinchEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, img,
    point, prelude::FluentBuilder, px, relative,
};
use gpui_base::spring;
use gpui_component::{
    Icon, Sizable, StyledExt, Theme, ThemeMode, TitleBar,
    button::{Button, ButtonVariants},
    h_flex,
    input::{InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
    v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::history::{HistoryStack, UndoAction};
use day0_core::layout::{
    clamp_move_range, compute_allday_span_resize, compute_drag_create_range, compute_resize_bottom,
    compute_resize_top, layout_day_timed, x_to_day_index, y_to_exact_minutes, y_to_minutes,
};
use day0_core::model::{
    AppLang, AppPrefs, CalendarColor, CalendarEvent, CardStyle, Recurrence, ScreenTimeRange,
    TodoFilter, TodoItem, ViewMode, format_minutes, weekday_long,
};
use day0_core::nlp::{
    CandidateTier, NlTokenKind, ParsedSchedule, SlotCandidate, parse_nl_schedule, solve_candidates,
};
use day0_core::storage::{Day0Store, db_file_path};

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::drag::{AUTO_SCROLL_EDGE_PX, BoundsTracker, DragKind, DragSession};
use crate::ui::editor::EventDraft;
use crate::ui::i18n::UiText;
use crate::ui::liquid_pill::{CardFlowAnimator, LiquidPillState};
use crate::ui::motion::{
    NumericRollBank, SPRING_CONTROL, SPRING_OVER, SPRING_PANEL, SPRING_REEL, estimate_pill_width,
    smoothstep,
};
use crate::ui::nl_composer::{
    NlMode, rewrite_buffer_phrase, rewrite_duration_phrase, rewrite_soft_cue,
};
use crate::ui::screen_time::ScreenTimeRuntime;
use crate::ui::settings_menu::DENSITY_PRESETS;
use crate::ui::settings_window::{PREFS_OPEN_SPRING, SettingsTab};

pub(crate) const TIME_GUTTER_W: f32 = 58.0;
pub(crate) const DAY_SPAN_OPTIONS: [usize; 6] = [1, 3, 5, 7, 8, 14];
pub(crate) const DEFAULT_HOUR_HEIGHT: f32 = 62.0;
pub(crate) const MIN_HOUR_HEIGHT: f32 = 32.0;
pub(crate) const MAX_HOUR_HEIGHT: f32 = 112.0;

#[derive(Clone, Debug)]
pub(crate) struct ZoomHudState {
    pub is_density: bool,
    pub label: String,
    pub numeric_val: i32,
    pub shown_at: Instant,
    pub edge_bump_at: Option<Instant>,
    pub edge_bump_dir: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RulerDrag {
    pub origin_x: f32,
    pub origin_duration: u16,
    pub moved: bool,
}

pub struct Day0App {
    pub(crate) store: Day0Store,
    pub(crate) events: Vec<CalendarEvent>,
    pub(crate) todos: Vec<TodoItem>,
    pub(crate) prefs: AppPrefs,
    pub(crate) history: HistoryStack,
    pub(crate) anchor_date: NaiveDate,
    pub(crate) mini_month: NaiveDate,
    pub(crate) selected_date: NaiveDate,
    pub(crate) hidden_colors: HashSet<CalendarColor>,
    pub(crate) todo_filter: TodoFilter,
    pub(crate) span_menu_open: bool,
    pub(crate) span_menu_hover: usize,
    pub(crate) settings_open: bool,
    pub(crate) prefs_window_open: bool,
    pub(crate) prefs_tab: SettingsTab,
    pub(crate) prefs_tab_at: Option<Instant>,
    pub(crate) prefs_offset: Point<Pixels>,
    pub(crate) prefs_drag: Option<(Point<Pixels>, Point<Pixels>)>,
    /// 首次启动开场动画与新手引导（支持设置页随时重播）
    pub(crate) onboarding_open: bool,
    pub(crate) onboarding_step: u8,
    pub(crate) onboarding_started_at: Option<Instant>,
    pub(crate) onboarding_step_at: Option<Instant>,
    pub(crate) onboarding_closing_at: Option<Instant>,
    pub(crate) onboarding_preview_anim: crate::ui::onboarding::OnboardingPreviewAnim,
    pub(crate) lang_reel_open: bool,
    pub(crate) lang_reel_hover: usize,
    pub(crate) shortcuts_expanded: bool,
    pub(crate) lang_switch_at: Option<Instant>,
    pub(crate) draft: Option<EventDraft>,
    pub(crate) popover_opened_at: Option<Instant>,
    pub(crate) popover_nudge_at: Option<Instant>,
    /// 轻浮层内联时间选择器状态：0/3=关闭，1=调开始时间，2=调结束时间
    pub(crate) popover_time_picker: u8,
    /// 轻浮层内联图标选择器展开状态（与时间选择器/刻度尺互斥）
    pub(crate) popover_icon_picker: bool,
    pub(crate) ruler_drag: Option<RulerDrag>,
    pub(crate) ruler_expanded: bool,
    pub(crate) agenda_peek: Option<(String, NaiveDate)>,
    pub(crate) agenda_peek_changed_at: Option<Instant>,
    pub(crate) agenda_show_ended: bool,
    pub(crate) drag: Option<DragSession>,
    pub(crate) last_dragged_event_id: Option<String>,
    pub(crate) card_flow: CardFlowAnimator,
    pub(crate) liquid_pill: LiquidPillState,
    /// Apple `.numericText()` 风格逐位数字滚动状态银行（零静止开销）
    pub(crate) numeric_rolls: NumericRollBank,
    /// 当前帧平滑弹簧渲染中的每小时高度（驱动网格线、红线、红胶囊与卡片 1:1 同步缩放）
    pub(crate) rendered_hour_h: f32,
    /// Ctrl+滚轮缩放密度时的指针纵坐标锚点（相对网格视口顶边；滑块/预设时为 None 居中锚定）
    pub(crate) zoom_anchor_y: Option<f32>,
    /// Alt+滚轮切换天数时的平滑累积器（兼容离散滚轮与精密触控板，防连跳）
    pub(crate) alt_wheel_accum: f32,
    pub(crate) alt_wheel_last_at: Option<Instant>,
    /// 防抖落盘代次（连续滚轮缩放仅在停手 260ms 后写盘一次，零 IO 抖动）
    pub(crate) zoom_save_gen: u64,
    /// 复用手机版右上角轻盈悬浮缩放徽标（`1.2×` 密度 / `5 天` 天数，支持逐位滚字与自动淡隐）
    pub(crate) zoom_hud: Option<ZoomHudState>,
    pub(crate) zoom_hud_active: bool,
    /// 视图模式（网格 ↔ 议程）与天数切换时间戳（驱动轻盈过渡与议程新增日柔入）
    pub(crate) view_mode_changed_at: Option<Instant>,
    pub(crate) days_changed_at: Option<Instant>,
    /// 最近一次拉伸时长卡片缓存（用于松手/缩成矮卡时右下角时长胶囊丝滑淡出退场）
    pub(crate) last_resize_pill: Option<(String, NaiveDate, u16)>,
    pub(crate) autoscroll_running: bool,
    pub(crate) status_hint: Option<SharedString>,
    pub(crate) screen_time: ScreenTimeRuntime,
    pub(crate) now_mins: u16,
    pub(crate) today: NaiveDate,

    pub(crate) focus_handle: FocusHandle,
    pub(crate) grid_scroll: ScrollHandle,
    pub(crate) st_scroll: ScrollHandle,
    pub(crate) st_pending_scroll: bool,
    pub(crate) allday_bounds: BoundsTracker,
    pub(crate) grid_viewport_bounds: BoundsTracker,
    pub(crate) grid_content_bounds: BoundsTracker,
    pub(crate) settings_btn_bounds: BoundsTracker,
    pub(crate) zoom_slider: Entity<SliderState>,
    pub(crate) todo_input: Entity<InputState>,
    pub(crate) draft_title_input: Entity<InputState>,
    pub(crate) draft_notes_input: Entity<InputState>,
    pub(crate) nl_input: Entity<InputState>,
    pub(crate) nl_mode: NlMode,
    pub(crate) nl_opened_at: Option<Instant>,
    pub(crate) nl_nudge_at: Option<Instant>,
    pub(crate) nl_flash_at: Option<Instant>,
    pub(crate) nl_flash_kind: Option<NlTokenKind>,
    pub(crate) nl_last_programmatic_text: Option<String>,
    pub(crate) nl_day_soft_override: Option<bool>,
    pub(crate) nl_time_soft_override: Option<bool>,
    pub(crate) nl_duration_override: Option<u16>,
    pub(crate) nl_prep_override: Option<Option<u16>>,
    pub(crate) nl_followup_override: Option<Option<u16>>,
    pub(crate) nl_color_override: Option<CalendarColor>,
    pub(crate) nl_spec: ParsedSchedule,
    pub(crate) nl_candidates: Vec<SlotCandidate>,
    pub(crate) nl_hover_candidate: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl Day0App {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Day0Store::open().expect("无法初始化 Day0 本地数据库");
        let events = store.load_events();
        let todos = store.load_todos();
        let prefs = store.load_prefs();

        Theme::change(
            if prefs.dark_mode {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );

        let now = Local::now();
        let today = now.date_naive();
        let now_mins = (now.hour() * 60 + now.minute()) as u16;
        let mini_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);

        let zoom_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_HOUR_HEIGHT)
                .max(MAX_HOUR_HEIGHT)
                .step(2.0)
                .default_value(prefs.hour_height)
        });

        let init_txt = UiText::of(prefs.lang);
        let todo_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.todo_placeholder));
        let draft_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.title_placeholder));
        let draft_notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.notes_placeholder));
        let nl_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.nl_pill_placeholder));

        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe(&zoom_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = event {
                let next_h = val.start().clamp(MIN_HOUR_HEIGHT, MAX_HOUR_HEIGHT);
                if (this.prefs.hour_height - next_h).abs() > 0.1 {
                    this.zoom_anchor_y = None;
                    this.prefs.hour_height = next_h;
                    this.schedule_prefs_save(cx);
                    let ratio = (next_h / DEFAULT_HOUR_HEIGHT).clamp(0.4, 2.0);
                    this.flash_zoom_hud(
                        true,
                        format!("{ratio:.1}×"),
                        (ratio * 10.0).round() as i32,
                        0.0,
                        cx,
                    );
                    cx.notify();
                }
            }
        }));

        subscriptions.push(cx.subscribe_in(
            &todo_input,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let text = state.read(cx).value().trim().to_string();
                    if !text.is_empty() {
                        this.add_todo(text, cx);
                        state.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &draft_title_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if this.draft.is_some() {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    this.save_draft(window, cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &nl_input,
            window,
            |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let cur = state.read(cx).value().to_string();
                    if this.nl_last_programmatic_text.as_deref() == Some(cur.as_str()) {
                        this.nl_last_programmatic_text = None;
                        return;
                    }
                    this.nl_last_programmatic_text = None;
                    this.nl_day_soft_override = None;
                    this.nl_time_soft_override = None;
                    this.nl_duration_override = None;
                    this.nl_prep_override = None;
                    this.nl_followup_override = None;
                    this.refresh_nl_solver(cx);
                }
                InputEvent::PressEnter { .. } => {
                    this.submit_nl_composer(window, cx);
                }
                _ => {}
            },
        ));

        let grid_scroll = ScrollHandle::new();
        grid_scroll.set_offset(point(px(0.0), px(-(prefs.hour_height * 6.1))));
        let st_scroll = ScrollHandle::new();

        // 每 30 秒后台刷新一次当前红线时刻，并在 ClipFlow 后续启动或迁移目录时自动重连
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(StdDuration::from_secs(30))
                    .await;
                let alive = weak
                    .update(cx, |this, cx| {
                        let now = Local::now();
                        this.today = now.date_naive();
                        this.now_mins = (now.hour() * 60 + now.minute()) as u16;
                        if !this.screen_time.is_connected() {
                            if this.screen_time.try_auto_reconnect(
                                this.prefs.clipflow_data_dir.as_deref(),
                                this.prefs.lang,
                            ) {
                                this.st_pending_scroll = true;
                            }
                        } else {
                            this.screen_time.maybe_poll_version(
                                this.prefs.clipflow_data_dir.as_deref(),
                                this.prefs.lang,
                                false,
                            );
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let init_nl_spec = parse_nl_schedule("", today, prefs.lang);

        let init_hour_h = prefs.hour_height;
        let show_onboarding = !prefs.has_completed_onboarding;
        let onboard_now = show_onboarding.then(Instant::now);
        let onboarding_preview_anim =
            crate::ui::onboarding::OnboardingPreviewAnim::from_prefs(&prefs);
        let screen_time =
            ScreenTimeRuntime::discover_and_open(prefs.clipflow_data_dir.as_deref(), prefs.lang);
        Self {
            store,
            events,
            todos,
            prefs,
            history: HistoryStack::new(),
            anchor_date: today,
            mini_month,
            selected_date: today,
            hidden_colors: HashSet::new(),
            todo_filter: TodoFilter::Active,
            span_menu_open: false,
            span_menu_hover: 0,
            settings_open: false,
            prefs_window_open: false,
            prefs_tab: SettingsTab::General,
            prefs_tab_at: None,
            prefs_offset: point(px(0.0), px(0.0)),
            prefs_drag: None,
            onboarding_open: show_onboarding,
            onboarding_step: 0,
            onboarding_started_at: onboard_now,
            onboarding_step_at: onboard_now,
            onboarding_closing_at: None,
            onboarding_preview_anim,
            lang_reel_open: false,
            lang_reel_hover: 0,
            shortcuts_expanded: false,
            lang_switch_at: None,
            draft: None,
            popover_opened_at: None,
            popover_nudge_at: None,
            popover_time_picker: 0,
            popover_icon_picker: false,
            ruler_drag: None,
            ruler_expanded: false,
            agenda_peek: None,
            agenda_peek_changed_at: None,
            agenda_show_ended: false,
            drag: None,
            last_dragged_event_id: None,
            card_flow: CardFlowAnimator::default(),
            liquid_pill: LiquidPillState::default(),
            numeric_rolls: NumericRollBank::default(),
            rendered_hour_h: init_hour_h,
            zoom_anchor_y: None,
            alt_wheel_accum: 0.0,
            alt_wheel_last_at: None,
            zoom_save_gen: 0,
            zoom_hud: None,
            zoom_hud_active: false,
            view_mode_changed_at: None,
            days_changed_at: None,
            last_resize_pill: None,
            autoscroll_running: false,
            status_hint: None,
            screen_time,
            now_mins,
            today,
            focus_handle,
            grid_scroll,
            st_scroll,
            st_pending_scroll: true,
            allday_bounds: BoundsTracker::default(),
            grid_viewport_bounds: BoundsTracker::default(),
            grid_content_bounds: BoundsTracker::default(),
            settings_btn_bounds: BoundsTracker::default(),
            zoom_slider,
            todo_input,
            draft_title_input,
            draft_notes_input,
            nl_input,
            nl_mode: NlMode::Idle,
            nl_opened_at: None,
            nl_nudge_at: None,
            nl_flash_at: None,
            nl_flash_kind: None,
            nl_last_programmatic_text: None,
            nl_day_soft_override: None,
            nl_time_soft_override: None,
            nl_duration_override: None,
            nl_prep_override: None,
            nl_followup_override: None,
            nl_color_override: None,
            nl_spec: init_nl_spec,
            nl_candidates: Vec::new(),
            nl_hover_candidate: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn visible_days(&self) -> Vec<NaiveDate> {
        let count = self.prefs.days_count.clamp(1, 14);
        (0..count)
            .map(|i| self.anchor_date + Duration::days(i as i64))
            .collect()
    }

    pub(crate) fn visible_events(&self) -> Vec<CalendarEvent> {
        self.events
            .iter()
            .filter(|ev| !self.hidden_colors.contains(&ev.color))
            .cloned()
            .collect()
    }

    pub(crate) fn flash_hint(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text: SharedString = msg.into();
        self.status_hint = Some(text.clone());
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(2200))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.status_hint.as_ref() == Some(&text) {
                    this.status_hint = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_settings_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.lang_reel_open = false;
        self.shortcuts_expanded = false;
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.draft = None;
        self.nl_mode = NlMode::Idle;
        self.prefs_window_open = true;
        self.prefs_offset = point(px(0.0), px(0.0));
        self.prefs_drag = None;
        self.prefs_tab_at = Some(Instant::now());
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn close_settings_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs_drag = None;
        if self.prefs_window_open {
            self.prefs_window_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn select_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        if self.prefs_tab != tab {
            self.prefs_tab = tab;
            self.prefs_tab_at = Some(Instant::now());
            cx.notify();
        }
    }

    pub(crate) fn on_prefs_drag_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((origin_mouse, origin_off)) = self.prefs_drag else {
            return;
        };
        if !ev.dragging() {
            self.prefs_drag = None;
            cx.notify();
            return;
        }
        self.prefs_offset = point(
            origin_off.x + (ev.position.x - origin_mouse.x),
            origin_off.y + (ev.position.y - origin_mouse.y),
        );
        cx.notify();
    }

    pub(crate) fn on_prefs_drag_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs_drag.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_settings_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings_menu(window, cx);
        } else {
            self.span_menu_open = false;
            self.screen_time.inspected = None;
            self.screen_time.bucket_menu_open = false;
            self.draft = None;
            self.settings_open = true;
            self.lang_reel_open = false;
            cx.notify();
        }
    }

    pub(crate) fn close_settings_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings_open = false;
            self.lang_reel_open = false;
            self.shortcuts_expanded = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn set_dark_mode(
        &mut self,
        dark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.dark_mode == dark {
            return;
        }
        self.prefs.dark_mode = dark;
        Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    fn toggle_dark_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_dark_mode(!self.prefs.dark_mode, window, cx);
    }

    pub(crate) fn set_show_lunar(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.prefs.show_lunar == show {
            return;
        }
        self.prefs.show_lunar = show;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_card_style(&mut self, style: CardStyle, cx: &mut Context<Self>) {
        if self.prefs.card_style == style {
            return;
        }
        self.prefs.card_style = style;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_density_preset(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next_h = DENSITY_PRESETS[idx.min(DENSITY_PRESETS.len() - 1)];
        self.zoom_anchor_y = None;
        self.prefs.hour_height = next_h;
        self.store.save_prefs(&self.prefs);
        self.zoom_slider
            .update(cx, |s, cx| s.set_value(next_h, window, cx));
        let ratio = (next_h / DEFAULT_HOUR_HEIGHT).clamp(0.4, 2.0);
        self.flash_zoom_hud(
            true,
            format!("{ratio:.1}×"),
            (ratio * 10.0).round() as i32,
            0.0,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn pick_language(
        &mut self,
        next: AppLang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lang_reel_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        if let Some(i) = AppLang::ALL.iter().position(|&l| l == next) {
            self.lang_reel_hover = i;
        }
        if self.prefs.lang != next {
            self.prefs.lang = next;
            self.store.save_prefs(&self.prefs);
            self.lang_switch_at = Some(Instant::now());
            let txt = UiText::of(next);
            self.todo_input
                .update(cx, |s, cx| s.set_placeholder(txt.todo_placeholder, window, cx));
            self.draft_title_input
                .update(cx, |s, cx| s.set_placeholder(txt.title_placeholder, window, cx));
            self.draft_notes_input
                .update(cx, |s, cx| s.set_placeholder(txt.notes_placeholder, window, cx));
            self.nl_input
                .update(cx, |s, cx| s.set_placeholder(txt.nl_pill_placeholder, window, cx));
            if self.nl_mode != NlMode::Idle {
                self.refresh_nl_solver(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn open_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let db = db_file_path();
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", db.display()))
                .spawn();
        }
        let msg = UiText::of(self.prefs.lang).hint_opened_data;
        self.close_settings_menu(window, cx);
        self.flash_hint(msg, cx);
    }

    pub(crate) fn open_external_url(&self, url: &str) {
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(url).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        }
    }

    pub(crate) fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.prefs.view_mode == mode {
            return;
        }
        self.prefs.view_mode = mode;
        if mode != ViewMode::Grid {
            self.nl_mode = NlMode::Idle;
        }
        self.span_menu_open = false;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.inspected = None;
        if mode == ViewMode::ScreenTime {
            if !self.screen_time.is_connected() {
                self.screen_time
                    .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
            } else {
                self.screen_time.maybe_poll_version(
                    self.prefs.clipflow_data_dir.as_deref(),
                    self.prefs.lang,
                    true,
                );
            }
            self.st_pending_scroll = true;
        }
        self.view_mode_changed_at = Some(Instant::now());
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_days_count(&mut self, count: usize, cx: &mut Context<Self>) {
        self.set_days_count_with_hud(count, false, cx);
    }

    pub(crate) fn set_days_count_with_hud(
        &mut self,
        count: usize,
        show_hud: bool,
        cx: &mut Context<Self>,
    ) {
        let clamped = count.clamp(1, 14);
        let changed = self.prefs.days_count != clamped;
        self.prefs.days_count = clamped;
        self.span_menu_open = false;
        if changed {
            self.days_changed_at = Some(Instant::now());
            self.schedule_prefs_save(cx);
            if self.nl_mode != NlMode::Idle {
                self.refresh_nl_solver(cx);
            }
        }
        if show_hud {
            let label = UiText::span_trigger_label(self.prefs.lang, clamped);
            self.flash_zoom_hud(false, label, clamped as i32, 0.0, cx);
        }
        cx.notify();
    }

    /// 防抖保存偏好（连续滚轮缩放不阻塞主线程磁盘 IO，停手 260ms 后一次性落盘）。
    pub(crate) fn schedule_prefs_save(&mut self, cx: &mut Context<Self>) {
        self.zoom_save_gen = self.zoom_save_gen.wrapping_add(1);
        let expected_gen = self.zoom_save_gen;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(260))
                .await;
            let _ = weak.update(cx, |this, _| {
                if this.zoom_save_gen == expected_gen {
                    this.store.save_prefs(&this.prefs);
                }
            });
        })
        .detach();
    }

    /// 复用手机版右上角轻盈悬浮缩放徽标（`1.2×` 显示密度 / `5 天` 天数视图，带边界橡皮筋轻弹与自动淡隐）。
    pub(crate) fn flash_zoom_hud(
        &mut self,
        is_density: bool,
        label: String,
        numeric_val: i32,
        edge_dir: f32,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if self
            .zoom_hud
            .as_ref()
            .is_some_and(|h| h.is_density != is_density)
        {
            self.numeric_rolls.reset("zoom-hud-val");
        }
        let (edge_bump_at, edge_bump_dir) = if edge_dir.abs() > 0.01 {
            (Some(now), edge_dir)
        } else {
            (None, 0.0)
        };
        self.zoom_hud = Some(ZoomHudState {
            is_density,
            label,
            numeric_val,
            shown_at: now,
            edge_bump_at,
            edge_bump_dir,
        });
        self.zoom_hud_active = true;
        let hide_ms = if is_density { 820 } else { 920 };
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(hide_ms))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this
                    .zoom_hud
                    .as_ref()
                    .is_some_and(|h| h.shown_at == now)
                {
                    this.zoom_hud_active = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 按住 Alt + 滚轮：网格/议程沿天数档位切换，屏幕时间沿 日↔周↔月↔年 丝滑切换。
    pub(crate) fn step_days_span(&mut self, delta_dir: i32, cx: &mut Context<Self>) {
        if self.prefs.view_mode == ViewMode::ScreenTime {
            let txt = UiText::of(self.prefs.lang);
            let order = [
                (ScreenTimeRange::Day, txt.st_day, 1),
                (ScreenTimeRange::Week, txt.st_week, 7),
                (ScreenTimeRange::Month, txt.st_month, 30),
                (ScreenTimeRange::Year, txt.st_year, 365),
            ];
            let cur_idx = order
                .iter()
                .position(|(r, _, _)| *r == self.prefs.screen_time_range)
                .unwrap_or(1);
            let next_idx = if delta_dir > 0 {
                cur_idx.saturating_sub(1)
            } else {
                (cur_idx + 1).min(order.len() - 1)
            };
            let (next_range, lbl, num) = order[next_idx];
            if next_idx == cur_idx {
                self.flash_zoom_hud(false, lbl.to_string(), num, delta_dir as f32, cx);
                cx.notify();
                return;
            }
            self.set_screen_time_range(next_range, cx);
            self.flash_zoom_hud(false, lbl.to_string(), num, 0.0, cx);
            return;
        }
        let cur = self.prefs.days_count.clamp(1, 14);
        let next = if delta_dir > 0 {
            DAY_SPAN_OPTIONS
                .iter()
                .rev()
                .copied()
                .find(|&d| d < cur)
                .unwrap_or(DAY_SPAN_OPTIONS[0])
        } else {
            DAY_SPAN_OPTIONS
                .iter()
                .copied()
                .find(|&d| d > cur)
                .unwrap_or(DAY_SPAN_OPTIONS[DAY_SPAN_OPTIONS.len() - 1])
        };
        if next == cur {
            let label = UiText::span_trigger_label(self.prefs.lang, cur);
            self.flash_zoom_hud(false, label, cur as i32, delta_dir as f32, cx);
            cx.notify();
            return;
        }
        self.set_days_count_with_hud(next, true, cx);
    }

    /// 按住 Ctrl + 滚轮（或触控板双指捏合）以鼠标指针所在时刻为锚点，指数平滑缩放每日显示密度（32–112 px/h）。
    pub(crate) fn zoom_density_by_wheel(
        &mut self,
        steps: f32,
        pointer_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let allow_density = self.prefs.view_mode == ViewMode::Grid
            || (self.prefs.view_mode == ViewMode::ScreenTime
                && matches!(
                    self.prefs.screen_time_range,
                    ScreenTimeRange::Day | ScreenTimeRange::Week
                ));
        if !allow_density || steps.abs() < 0.001 {
            return;
        }
        let vp = self.grid_viewport_bounds.get();
        let vp_h = f32::from(vp.size.height);
        if vp_h > 40.0
            && pointer_pos.y >= vp.origin.y
            && pointer_pos.y <= vp.origin.y + vp.size.height
        {
            self.zoom_anchor_y = Some(f32::from(pointer_pos.y - vp.origin.y).clamp(0.0, vp_h));
        } else {
            self.zoom_anchor_y = None;
        }

        let cur = self.prefs.hour_height;
        let factor = 1.12_f32.powf(steps.clamp(-4.0, 4.0));
        let mut raw_next = cur * factor;

        // 复用手机版 1.0× (62 px/h) 轻磁吸卡位：掠过标准密度时自动轻吸贴齐
        let crossed_default = (cur - DEFAULT_HOUR_HEIGHT) * (raw_next - DEFAULT_HOUR_HEIGHT) < 0.0;
        if (crossed_default || (raw_next - DEFAULT_HOUR_HEIGHT).abs() <= 2.2)
            && (cur - DEFAULT_HOUR_HEIGHT).abs() > 0.5
        {
            raw_next = DEFAULT_HOUR_HEIGHT;
        }

        let clamped = raw_next.clamp(MIN_HOUR_HEIGHT, MAX_HOUR_HEIGHT);
        let edge_dir = if raw_next < MIN_HOUR_HEIGHT - 0.1 && (cur - MIN_HOUR_HEIGHT).abs() < 0.2 {
            -1.0
        } else if raw_next > MAX_HOUR_HEIGHT + 0.1 && (cur - MAX_HOUR_HEIGHT).abs() < 0.2 {
            1.0
        } else {
            0.0
        };

        if (clamped - cur).abs() > 0.05 {
            self.prefs.hour_height = clamped;
            self.zoom_slider
                .update(cx, |s, cx| s.set_value(clamped, window, cx));
            self.schedule_prefs_save(cx);
        }
        let ratio = (clamped / DEFAULT_HOUR_HEIGHT).clamp(0.4, 2.0);
        self.flash_zoom_hud(
            true,
            format!("{ratio:.1}×"),
            (ratio * 10.0).round() as i32,
            edge_dir,
            cx,
        );
        cx.notify();
    }

    /// 统一拦截日历画布上的修饰键滚轮：
    /// - `Ctrl + 滚轮`：以指针所在时刻为锚点平滑缩放显示密度（阻断默认纵向滚动）；
    /// - `Alt + 滚轮`：沿天数档位（1/3/5/7/8/14 天）丝滑拉伸/收缩视图列宽（阻断默认纵向滚动）。
    pub(crate) fn handle_calendar_scroll(
        &mut self,
        ev: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.onboarding_open
            || self.prefs_window_open
            || self.draft.is_some()
            || self.nl_mode == NlMode::Composing
            || self.drag.is_some()
        {
            return;
        }

        let ctrl = ev.modifiers.control || ev.modifiers.platform;
        let alt = ev.modifiers.alt;
        if !ctrl && !alt {
            return;
        }

        // 优先拦截并阻止内层滚动容器同步上下滚动
        cx.stop_propagation();

        let (steps, is_discrete_lines) = match ev.delta {
            ScrollDelta::Lines(p) => {
                let raw = if p.y.abs() >= p.x.abs() { p.y } else { p.x };
                (raw / 3.0, true)
            }
            ScrollDelta::Pixels(p) => {
                let raw = if p.y.abs() >= p.x.abs() {
                    f32::from(p.y)
                } else {
                    f32::from(p.x)
                };
                (raw / 48.0, false)
            }
        };
        if steps.abs() < 0.002 {
            return;
        }

        if ctrl && !alt {
            self.zoom_density_by_wheel(steps, ev.position, window, cx);
        } else if alt && !ctrl {
            let now = Instant::now();
            if self
                .alt_wheel_last_at
                .is_some_and(|prev| now.duration_since(prev).as_secs_f32() > 0.28)
            {
                self.alt_wheel_accum = 0.0;
            }
            self.alt_wheel_last_at = Some(now);

            if is_discrete_lines && steps.abs() >= 0.65 {
                // 标准机械滚轮 1 格即刻响应 1 档，零残余累加防连跳
                self.alt_wheel_accum = 0.0;
                self.step_days_span(if steps > 0.0 { 1 } else { -1 }, cx);
            } else {
                // 精密触控板 / 无极滚轮平滑累加跨阈步进
                self.alt_wheel_accum += steps;
                const THRESH: f32 = 0.78;
                if self.alt_wheel_accum.abs() >= THRESH {
                    let dir = if self.alt_wheel_accum > 0.0 { 1 } else { -1 };
                    self.alt_wheel_accum -= (dir as f32) * THRESH;
                    self.step_days_span(dir, cx);
                }
            }
        }
    }

    /// 精密触控板双指捏合手势：直接复刻手机版双指缩放显示密度体验。
    pub(crate) fn handle_calendar_pinch(
        &mut self,
        ev: &PinchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.onboarding_open
            || self.prefs_window_open
            || self.draft.is_some()
            || self.nl_mode == NlMode::Composing
            || self.drag.is_some()
            || ev.delta.abs() < 0.0005
        {
            return;
        }
        cx.stop_propagation();
        self.zoom_density_by_wheel(ev.delta * 6.5, ev.position, window, cx);
    }

    /// 渲染复用自手机版的右上角轻盈悬浮缩放胶囊（`1.2×` 密度 / `5 天` 视图，带逐位滚字与弹簧自适宽）。
    pub(crate) fn render_zoom_hud_overlay(
        &mut self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let reduce = cx.reduce_motion();
        let target_vis = if self.zoom_hud_active { 1.0_f32 } else { 0.0_f32 };
        let hud_vis = if reduce {
            target_vis
        } else {
            spring("day0-zoom-hud-vis", target_vis, SPRING_OVER, window, cx).clamp(0.0, 1.0)
        };
        if !self.zoom_hud_active && hud_vis < 0.02 {
            self.zoom_hud = None;
            return None;
        }
        let hud = self.zoom_hud.clone()?;

        let target_w = (estimate_pill_width(&hud.label, 11.5, 10.0) + 18.0).max(58.0);
        let pill_w = if reduce {
            target_w
        } else {
            spring("day0-zoom-hud-w", target_w, SPRING_CONTROL, window, cx).max(52.0)
        };

        let mut bump_x = 0.0_f32;
        let mut bump_y = 0.0_f32;
        if !reduce {
            if let Some(at) = hud.edge_bump_at {
                let u = (at.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
                if u < 1.0 {
                    window.request_animation_frame();
                    let kick = (u * std::f32::consts::PI).sin() * (1.0 - u) * 3.5 * hud.edge_bump_dir;
                    if hud.is_density {
                        bump_y = -kick;
                    } else {
                        bump_x = kick;
                    }
                }
            }
        }

        let drop_y = (1.0 - hud_vis) * -6.0;
        let icon_name = if hud.is_density {
            IconName::ChevronsUpDown
        } else {
            IconName::Columns3
        };
        let rolled_val = self.numeric_rolls.render(
            "zoom-hud-val",
            &hud.label,
            hud.numeric_val,
            11.5,
            16.0,
            FontWeight::SEMIBOLD,
            pal.bg_window,
            reduce,
            window,
        );

        Some(
            div()
                .absolute()
                .top(px(10.0 + drop_y + bump_y))
                .right(px((14.0 - bump_x).max(6.0)))
                .w(px(pill_w))
                .h(px(26.0))
                .px_2p5()
                .rounded(px(999.0))
                .bg(pal.text_primary.alpha(0.92))
                .shadow_md()
                .opacity(smoothstep(0.0, 0.78, hud_vis))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .child(
                    Icon::new(icon_name)
                        .size(px(12.5))
                        .text_color(pal.bg_window.alpha(0.84)),
                )
                .child(rolled_val)
                .into_any_element(),
        )
    }

    fn shift_window(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        if self.prefs.view_mode == ViewMode::ScreenTime {
            if delta > 0 && !self.screen_time_can_go_next() {
                return;
            }
            match self.prefs.screen_time_range {
                ScreenTimeRange::Day => {
                    self.anchor_date = (self.anchor_date + Duration::days(delta)).min(self.today);
                }
                ScreenTimeRange::Week => {
                    self.anchor_date += Duration::days(delta * 7);
                }
                ScreenTimeRange::Month => {
                    self.anchor_date = shift_months(self.anchor_date, delta as i32);
                }
                ScreenTimeRange::Year => {
                    self.anchor_date = shift_months(self.anchor_date, (delta * 12) as i32);
                }
            }
            self.st_pending_scroll = true;
        } else {
            let step = if self.prefs.days_count <= 3 {
                self.prefs.days_count as i64
            } else {
                7
            };
            self.anchor_date += Duration::days(delta * step);
        }
        self.selected_date = self.anchor_date;
        self.mini_month =
            NaiveDate::from_ymd_opt(self.anchor_date.year(), self.anchor_date.month(), 1)
                .unwrap_or(self.anchor_date);
        if self.nl_mode != NlMode::Idle {
            self.refresh_nl_solver(cx);
        }
        cx.notify();
    }

    fn jump_today(&mut self, cx: &mut Context<Self>) {
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        if self.prefs.view_mode == ViewMode::ScreenTime || self.prefs.grid_compare_screen_time {
            if !self.screen_time.is_connected() {
                self.screen_time
                    .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
            } else {
                self.screen_time.force_refresh(
                    self.prefs.clipflow_data_dir.as_deref(),
                    self.prefs.lang,
                );
            }
            self.st_pending_scroll = true;
        }
        let today = Local::now().date_naive();
        self.today = today;
        self.anchor_date = today;
        self.selected_date = today;
        self.mini_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        if self.nl_mode != NlMode::Idle {
            self.refresh_nl_solver(cx);
        }
        cx.notify();
    }

    // ───────────────────────── 自然语言约束排期引擎 ─────────────────────────

    pub(crate) fn open_nl_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.lang_reel_open = false;
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.prefs_window_open = false;
        self.draft = None;
        self.nl_mode = NlMode::Composing;
        self.nl_opened_at = Some(Instant::now());
        self.nl_nudge_at = None;
        self.nl_hover_candidate = None;
        self.refresh_nl_solver(cx);
        let nl_focus = self.nl_input.read(cx).focus_handle(cx);
        window.focus(&nl_focus, cx);
        cx.notify();
    }

    pub(crate) fn close_nl_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.nl_mode != NlMode::Idle {
            self.nl_mode = NlMode::Idle;
            self.nl_hover_candidate = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn refresh_nl_solver(&mut self, cx: &mut Context<Self>) {
        let raw = self.nl_input.read(cx).value().to_string();
        let mut spec = parse_nl_schedule(&raw, self.today, self.prefs.lang);
        if let Some(ds) = self.nl_day_soft_override {
            spec.day_soft = ds;
        }
        if let Some(ts) = self.nl_time_soft_override {
            spec.time_soft = ts;
        }
        if let Some(dur) = self.nl_duration_override {
            spec.duration_mins = dur;
            spec.has_explicit_duration = true;
        }
        if let Some(prep) = self.nl_prep_override {
            spec.prep_mins = prep;
        }
        if let Some(fu) = self.nl_followup_override {
            spec.followup_mins = fu;
        }
        if let Some(col) = self.nl_color_override {
            spec.color = col;
        }

        let visible_days = self.visible_days();
        let visible_events = self.visible_events();
        let cands = if raw.trim().is_empty() {
            Vec::new()
        } else {
            solve_candidates(
                &spec,
                &visible_days,
                &visible_events,
                self.today,
                self.now_mins,
                self.prefs.lang,
            )
        };
        if let Some(hid) = self.nl_hover_candidate {
            if !cands.iter().any(|c| c.id == hid) {
                self.nl_hover_candidate = cands.first().map(|c| c.id);
            }
        }
        self.nl_spec = spec;
        self.nl_candidates = cands;
        cx.notify();
    }

    fn apply_nl_text_rewrite(
        &mut self,
        next_text: String,
        flash_kind: NlTokenKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nl_last_programmatic_text = Some(next_text.clone());
        self.nl_input
            .update(cx, |s, cx| s.set_value(next_text, window, cx));
        self.nl_flash_at = Some(Instant::now());
        self.nl_flash_kind = Some(flash_kind);
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn toggle_nl_day_soft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_soft = !self.nl_spec.day_soft;
        self.nl_day_soft_override = Some(next_soft);
        let raw = self.nl_input.read(cx).value().to_string();
        let day_tok = self
            .nl_spec
            .tokens
            .iter()
            .find(|t| t.kind == NlTokenKind::Day)
            .map(|t| t.text.as_str());
        let rewritten = rewrite_soft_cue(&raw, day_tok, next_soft, self.prefs.lang);
        self.apply_nl_text_rewrite(rewritten, NlTokenKind::Day, window, cx);
    }

    pub(crate) fn toggle_nl_time_soft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_soft = !self.nl_spec.time_soft;
        self.nl_time_soft_override = Some(next_soft);
        let raw = self.nl_input.read(cx).value().to_string();
        let time_tok = self
            .nl_spec
            .tokens
            .iter()
            .find(|t| t.kind == NlTokenKind::Time)
            .map(|t| t.text.as_str());
        let rewritten = rewrite_soft_cue(&raw, time_tok, next_soft, self.prefs.lang);
        self.apply_nl_text_rewrite(rewritten, NlTokenKind::Time, window, cx);
    }

    pub(crate) fn cycle_nl_duration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = Self::next_duration_step(self.nl_spec.duration_mins);
        self.nl_duration_override = Some(next);
        let raw = self.nl_input.read(cx).value().to_string();
        let dur_tok = self
            .nl_spec
            .tokens
            .iter()
            .find(|t| t.kind == NlTokenKind::Duration)
            .map(|t| t.text.as_str());
        let rewritten = rewrite_duration_phrase(&raw, dur_tok, next, self.prefs.lang);
        self.apply_nl_text_rewrite(rewritten, NlTokenKind::Duration, window, cx);
    }

    pub(crate) fn set_nl_prep(
        &mut self,
        mins: Option<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nl_prep_override = Some(mins);
        let raw = self.nl_input.read(cx).value().to_string();
        let prep_tok = self
            .nl_spec
            .tokens
            .iter()
            .find(|t| t.kind == NlTokenKind::Prep)
            .map(|t| t.text.as_str());
        let rewritten = rewrite_buffer_phrase(&raw, prep_tok, mins, true, self.prefs.lang);
        self.apply_nl_text_rewrite(rewritten, NlTokenKind::Prep, window, cx);
    }

    pub(crate) fn set_nl_followup(
        &mut self,
        mins: Option<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nl_followup_override = Some(mins);
        let raw = self.nl_input.read(cx).value().to_string();
        let fu_tok = self
            .nl_spec
            .tokens
            .iter()
            .find(|t| t.kind == NlTokenKind::FollowUp)
            .map(|t| t.text.as_str());
        let rewritten = rewrite_buffer_phrase(&raw, fu_tok, mins, false, self.prefs.lang);
        self.apply_nl_text_rewrite(rewritten, NlTokenKind::FollowUp, window, cx);
    }

    pub(crate) fn submit_nl_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.nl_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.refresh_nl_solver(cx);
        if self.nl_candidates.is_empty() {
            return;
        }

        // 精确单点且无冲突：直接回车一步到位创建
        if self.nl_spec.is_exact_single()
            && self.nl_candidates.len() == 1
            && self.nl_candidates[0].tier == CandidateTier::Perfect
        {
            self.commit_nl_candidate(self.nl_candidates[0].id, window, cx);
            return;
        }

        // 模糊时段 / 软约束 / 多候选：切入主网格沉浸式落位选择
        self.prefs.view_mode = ViewMode::Grid;
        let visible = self.visible_days();
        if !self.nl_candidates.iter().any(|c| visible.contains(&c.date)) {
            let first_day = self.nl_candidates[0].date;
            self.anchor_date = first_day;
            self.selected_date = first_day;
            self.mini_month =
                NaiveDate::from_ymd_opt(first_day.year(), first_day.month(), 1).unwrap_or(first_day);
            self.refresh_nl_solver(cx);
        }
        if let Some(first_start) = self.nl_candidates.iter().map(|c| c.start_min).min() {
            let scroll_hour = ((first_start as f32 / 60.0) - 1.4).max(0.0);
            self.grid_scroll
                .set_offset(point(px(0.0), px(-(scroll_hour * self.prefs.hour_height))));
        }
        self.nl_mode = NlMode::Picking;
        self.nl_hover_candidate = self.nl_candidates.first().map(|c| c.id);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn commit_nl_candidate(
        &mut self,
        cand_id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cand) = self.nl_candidates.iter().find(|c| c.id == cand_id).cloned() else {
            return;
        };
        let txt = UiText::of(self.prefs.lang);
        let title = if self.nl_spec.title.is_empty() {
            txt.untitled_event.to_string()
        } else {
            self.nl_spec.title.clone()
        };

        let mut created: Vec<CalendarEvent> = Vec::with_capacity(3);
        if let Some((ps, pe)) = cand.prep_slot {
            created.push(CalendarEvent {
                id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                title: format!("{title} · {}", txt.nl_prep_suffix),
                notes: String::new(),
                start_date: cand.date,
                end_date: cand.date,
                all_day: false,
                start_min: ps,
                end_min: pe,
                color: self.nl_spec.color,
                recurrence: Recurrence::None,
                todo_id: None,
                completed: false,
                secondary: false,
                icon: None,
            });
        }
        created.push(CalendarEvent {
            id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
            title: title.clone(),
            notes: String::new(),
            start_date: cand.date,
            end_date: cand.date,
            all_day: false,
            start_min: cand.start_min,
            end_min: cand.end_min,
            color: self.nl_spec.color,
            recurrence: self.nl_spec.recurrence,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
        });
        if let Some((fs, fe)) = cand.followup_slot {
            created.push(CalendarEvent {
                id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                title: format!("{title} · {}", txt.nl_followup_suffix),
                notes: String::new(),
                start_date: cand.date,
                end_date: cand.date,
                all_day: false,
                start_min: fs,
                end_min: fe,
                color: self.nl_spec.color,
                recurrence: Recurrence::None,
                todo_id: None,
                completed: false,
                secondary: false,
                icon: None,
            });
        }

        let mut saved: Vec<CalendarEvent> = Vec::with_capacity(created.len());
        for ev in created {
            if self.store.upsert_event(&ev).is_ok() {
                self.apply_event_upsert_in_mem(ev.clone());
                saved.push(ev);
            }
        }
        if !saved.is_empty() {
            self.history.push(UndoAction::CreateBatch {
                label: "自然语言新建",
                created: saved,
            });
        }

        // 重置自然语言浮窗并聚焦落位日期
        self.nl_last_programmatic_text = Some(String::new());
        self.nl_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.nl_day_soft_override = None;
        self.nl_time_soft_override = None;
        self.nl_duration_override = None;
        self.nl_prep_override = None;
        self.nl_followup_override = None;
        self.nl_color_override = None;
        self.nl_candidates.clear();
        self.nl_hover_candidate = None;
        self.nl_mode = NlMode::Idle;
        self.selected_date = cand.date;
        if !self.visible_days().contains(&cand.date) {
            self.anchor_date = cand.date;
            self.mini_month =
                NaiveDate::from_ymd_opt(cand.date.year(), cand.date.month(), 1).unwrap_or(cand.date);
        }
        window.focus(&self.focus_handle, cx);
        self.flash_hint(txt.nl_created_hint, cx);
    }

    // ───────────────────────── 日程编辑与撤销/重做 ─────────────────────────

    pub(crate) fn close_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        if self.draft.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn trigger_popover_nudge(&mut self) {
        self.popover_nudge_at = Some(Instant::now());
    }

    pub(crate) fn select_agenda_peek(
        &mut self,
        id: String,
        day: NaiveDate,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .agenda_peek
            .as_ref()
            .is_some_and(|(pid, pday)| pid == &id && *pday == day);
        self.agenda_peek = Some((id, day));
        if !same {
            self.agenda_peek_changed_at = Some(Instant::now());
        }
        cx.notify();
    }

    pub(crate) fn on_ruler_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut rd) = self.ruler_drag else {
            return;
        };
        if !ev.dragging() {
            self.ruler_drag = None;
            cx.notify();
            return;
        }
        let Some(draft) = &mut self.draft else {
            self.ruler_drag = None;
            return;
        };
        let dx = f32::from(ev.position.x) - rd.origin_x;
        if !rd.moved && dx.abs() >= 3.0 {
            rd.moved = true;
            self.ruler_drag = Some(rd);
        }
        if !rd.moved {
            return;
        }
        // 每 6px 约 5 分钟，默认 15m 清晰磁吸卡位，按住 Alt 解锁 5m 精细拨动
        let step = if ev.modifiers.alt { 5_i32 } else { 15_i32 };
        let delta_mins = (dx / 6.0 * 5.0).round() as i32;
        let max_dur = (24 * 60 - draft.start_min as i32).clamp(15, 8 * 60);
        let raw = (rd.origin_duration as i32 + delta_mins).clamp(15, max_dur);
        let snapped = (((raw + step / 2) / step) * step).clamp(15, max_dur) as u16;
        if draft.duration_mins() != snapped {
            draft.set_duration(snapped);
            cx.notify();
        }
    }

    pub(crate) fn on_ruler_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(rd) = self.ruler_drag.take() {
            if rd.moved {
                // 拖拽结束后丝滑收回纯净胶囊
                self.ruler_expanded = false;
            } else {
                // 单击 `↔ 时长` 切换展开/收起刻度盘
                self.ruler_expanded = !self.ruler_expanded;
            }
            cx.notify();
        }
    }

    pub(crate) fn delete_event_by_id(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(removed) = self.events.iter().find(|e| e.id == id).cloned() {
            if self.store.delete_event(id).is_ok() {
                self.events.retain(|e| e.id != id);
                for todo in &mut self.todos {
                    if todo.scheduled_event_id.as_deref() == Some(id) {
                        todo.scheduled_event_id = None;
                        let _ = self.store.upsert_todo(todo);
                    }
                }
                if self
                    .agenda_peek
                    .as_ref()
                    .is_some_and(|(pid, _)| pid == id)
                {
                    self.agenda_peek = None;
                }
                self.history.push(UndoAction::DeleteEvent {
                    label: "删除日程",
                    removed,
                });
                self.flash_hint(UiText::of(self.prefs.lang).hint_deleted_event, cx);
                cx.notify();
            }
        }
    }

    pub(crate) fn open_new_event(
        &mut self,
        date: NaiveDate,
        start_min: u16,
        end_min: u16,
        anchor: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.nl_mode = NlMode::Idle;
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        self.popover_opened_at = Some(Instant::now());
        self.popover_nudge_at = None;
        self.numeric_rolls.reset("ed-start");
        self.numeric_rolls.reset("ed-end");
        self.numeric_rolls.reset("ed-dur-pill");
        self.numeric_rolls.reset("ed-dur-row");
        self.draft = Some(EventDraft::new_range(date, start_min, end_min, anchor));
        self.draft_title_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.draft_notes_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        let title_focus = self.draft_title_input.read(cx).focus_handle(cx);
        window.focus(&title_focus, cx);
        cx.notify();
    }

    pub(crate) fn open_edit_event(
        &mut self,
        id: &str,
        anchor: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ev) = self.events.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        self.popover_opened_at = Some(Instant::now());
        self.popover_nudge_at = None;
        self.numeric_rolls.reset("ed-start");
        self.numeric_rolls.reset("ed-end");
        self.numeric_rolls.reset("ed-dur-pill");
        self.numeric_rolls.reset("ed-dur-row");
        self.draft = Some(EventDraft::from_event(&ev, anchor));
        self.draft_title_input
            .update(cx, |s, cx| s.set_value(ev.title.clone(), window, cx));
        self.draft_notes_input
            .update(cx, |s, cx| s.set_value(ev.notes.clone(), window, cx));
        let title_focus = self.draft_title_input.read(cx).focus_handle(cx);
        window.focus(&title_focus, cx);
        cx.notify();
    }

    fn apply_event_upsert_in_mem(&mut self, ev: CalendarEvent) {
        if let Some(slot) = self.events.iter_mut().find(|e| e.id == ev.id) {
            *slot = ev.clone();
        } else {
            self.events.push(ev.clone());
        }
        if let Some(todo_id) = ev.todo_id.as_deref() {
            if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                todo.completed = ev.completed;
                let _ = self.store.upsert_todo(todo);
            }
        }
    }

    fn commit_event_change(
        &mut self,
        label: &'static str,
        next: CalendarEvent,
        cx: &mut Context<Self>,
    ) {
        let before = self.events.iter().find(|e| e.id == next.id).cloned();
        if self.store.upsert_event(&next).is_ok() {
            self.apply_event_upsert_in_mem(next.clone());
            self.history.push(UndoAction::UpsertEvent {
                label,
                before,
                after: next,
            });
            self.flash_hint(format!("已{label}"), cx);
        }
    }

    pub(crate) fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        let Some(draft) = self.draft.take() else {
            return;
        };
        let is_new = draft.id.is_none();
        let title = self.draft_title_input.read(cx).value().trim().to_string();
        let notes = self.draft_notes_input.read(cx).value().trim().to_string();
        let txt = UiText::of(self.prefs.lang);
        let title = if title.is_empty() {
            txt.untitled_event.to_string()
        } else {
            title
        };
        let ev = draft.into_event(title, notes);
        self.commit_event_change(if is_new { "新建日程" } else { "更新日程" }, ev, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn delete_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        let Some(draft) = self.draft.take() else {
            return;
        };
        if let Some(id) = draft.id {
            self.delete_event_by_id(&id, cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.history.pop_undo() else {
            return;
        };
        let label = action.label();
        match action {
            UndoAction::UpsertEvent { before, after, .. } => match before {
                Some(prev) => {
                    if self.store.upsert_event(&prev).is_ok() {
                        self.apply_event_upsert_in_mem(prev);
                    }
                }
                None => {
                    if self.store.delete_event(&after.id).is_ok() {
                        self.events.retain(|e| e.id != after.id);
                    }
                }
            },
            UndoAction::DeleteEvent { removed, .. } => {
                if self.store.upsert_event(&removed).is_ok() {
                    self.apply_event_upsert_in_mem(removed);
                }
            }
            UndoAction::ScheduleTodo {
                todo_before, event, ..
            } => {
                let _ = self.store.delete_event(&event.id);
                self.events.retain(|e| e.id != event.id);
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_before.id) {
                    *slot = todo_before.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::CreateBatch { created, .. } => {
                for ev in created {
                    let _ = self.store.delete_event(&ev.id);
                    self.events.retain(|e| e.id != ev.id);
                }
            }
        }
        self.flash_hint(format!("已撤销：{label}"), cx);
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.history.pop_redo() else {
            return;
        };
        let label = action.label();
        match action {
            UndoAction::UpsertEvent { after, .. } => {
                if self.store.upsert_event(&after).is_ok() {
                    self.apply_event_upsert_in_mem(after);
                }
            }
            UndoAction::DeleteEvent { removed, .. } => {
                if self.store.delete_event(&removed.id).is_ok() {
                    self.events.retain(|e| e.id != removed.id);
                }
            }
            UndoAction::ScheduleTodo {
                todo_after, event, ..
            } => {
                if self.store.upsert_event(&event).is_ok() {
                    self.apply_event_upsert_in_mem(event);
                }
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_after.id) {
                    *slot = todo_after.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::CreateBatch { created, .. } => {
                for ev in created {
                    if self.store.upsert_event(&ev).is_ok() {
                        self.apply_event_upsert_in_mem(ev);
                    }
                }
            }
        }
        self.flash_hint(format!("已重做：{label}"), cx);
    }

    pub(crate) fn toggle_event_completed(&mut self, event_id: &str, cx: &mut Context<Self>) {
        let mut linked_todo: Option<(String, bool)> = None;
        if let Some(ev) = self.events.iter_mut().find(|e| e.id == event_id) {
            ev.completed = !ev.completed;
            let _ = self.store.upsert_event(ev);
            if let Some(tid) = ev.todo_id.clone() {
                linked_todo = Some((tid, ev.completed));
            }
        }
        if let Some((tid, done)) = linked_todo {
            if let Some(todo) = self.todos.iter_mut().find(|t| t.id == tid) {
                todo.completed = done;
                let _ = self.store.upsert_todo(todo);
            }
        }
        cx.notify();
    }

    // ───────────────────────── Todo 操作 ─────────────────────────

    pub(crate) fn add_todo(&mut self, title: String, cx: &mut Context<Self>) {
        let todo = TodoItem {
            id: format!("todo-{}", uuid::Uuid::new_v4().simple()),
            title,
            notes: String::new(),
            due_date: Some(self.selected_date),
            priority: 1,
            color: CalendarColor::Amber,
            completed: false,
            scheduled_event_id: None,
            created_at_ms: Local::now().timestamp_millis(),
        };
        if self.store.upsert_todo(&todo).is_ok() {
            self.todos.insert(0, todo);
            self.flash_hint(UiText::of(self.prefs.lang).hint_added_todo, cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let mut linked_ev: Option<(String, bool)> = None;
        if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
            todo.completed = !todo.completed;
            let _ = self.store.upsert_todo(todo);
            if let Some(ev_id) = todo.scheduled_event_id.clone() {
                linked_ev = Some((ev_id, todo.completed));
            }
        }
        if let Some((ev_id, done)) = linked_ev {
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == ev_id) {
                ev.completed = done;
                let _ = self.store.upsert_event(ev);
            }
        }
        cx.notify();
    }

    pub(crate) fn delete_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        if self.store.delete_todo(todo_id).is_ok() {
            self.todos.retain(|t| t.id != todo_id);
        }
        cx.notify();
    }

    pub(crate) fn schedule_todo_auto(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let Some(todo) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        let target_day = todo.due_date.unwrap_or(self.selected_date);
        let existing = layout_day_timed(&self.events, target_day, false);

        let mut candidate = if target_day == self.today {
            ((self.now_mins / 60) + 1).clamp(8, 22) * 60
        } else {
            9 * 60
        };
        while candidate + 60 <= 23 * 60 {
            let clash = existing
                .iter()
                .any(|b| b.start_min < candidate + 60 && b.end_min > candidate);
            if !clash {
                break;
            }
            candidate += 30;
        }
        self.schedule_todo_at(todo_id, target_day, candidate.min(22 * 60), cx);
    }

    pub(crate) fn schedule_todo_at(
        &mut self,
        todo_id: &str,
        target_day: NaiveDate,
        start_min: u16,
        cx: &mut Context<Self>,
    ) {
        let Some(todo_before) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        let start = start_min.min(23 * 60);
        let end = (start + 60).min(24 * 60);
        let ev = CalendarEvent {
            id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
            title: todo_before.title.clone(),
            notes: todo_before.notes.clone(),
            start_date: target_day,
            end_date: target_day,
            all_day: false,
            start_min: start,
            end_min: end,
            color: todo_before.color,
            recurrence: Recurrence::None,
            todo_id: Some(todo_before.id.clone()),
            completed: todo_before.completed,
            secondary: false,
            icon: None,
        };
        if self.store.upsert_event(&ev).is_ok() {
            let mut todo_after = todo_before.clone();
            todo_after.scheduled_event_id = Some(ev.id.clone());
            todo_after.due_date = Some(target_day);
            let _ = self.store.upsert_todo(&todo_after);
            if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                *slot = todo_after.clone();
            }
            self.events.push(ev.clone());
            self.history.push(UndoAction::ScheduleTodo {
                label: "排入日程",
                todo_before,
                todo_after,
                event: ev,
            });
            let visible = self.visible_days();
            if !visible.contains(&target_day) {
                self.anchor_date = target_day;
            }
            self.flash_hint(
                format!(
                    "已排入 {} {}",
                    target_day.format("%m/%d"),
                    format_minutes(start)
                ),
                cx,
            );
        }
        cx.notify();
    }

    // ───────────────────────── 直接拖拽引擎（Move / Resize / Create / AllDay / Todo） ─────────────────────────

    pub(crate) fn begin_drag(&mut self, session: DragSession, cx: &mut Context<Self>) {
        self.drag = Some(session);
        self.ensure_autoscroll_loop(cx);
        cx.notify();
    }

    pub(crate) fn start_event_move_drag(
        &mut self,
        event: CalendarEvent,
        display_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let content = self.grid_content_bounds.get();
        let local_y = f32::from(ev.position.y - content.origin.y);
        let pointer_mins = y_to_exact_minutes(local_y, self.prefs.hour_height);
        let grab_offset_mins = (pointer_mins - event.start_min as f32)
            .clamp(0.0, event.duration_mins().max(15) as f32);
        let target_start_min = event.start_min;
        let target_end_min = event.end_min;
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::MoveEvent {
                    event,
                    display_date,
                    grab_offset_mins,
                    target_date: display_date,
                    target_start_min,
                    target_end_min,
                },
            ),
            cx,
        );
    }

    pub(crate) fn start_event_resize_top(
        &mut self,
        event: CalendarEvent,
        display_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let target_start_min = event.start_min;
        // 顶/底拉伸热区永不触发编辑弹窗，按下即激活液态时间胶囊零延迟渗出（复刻 `z1_ooze_start`）
        let mut session = DragSession::new(
            ev.position,
            ev.modifiers.alt,
            DragKind::ResizeTop {
                event,
                display_date,
                target_start_min,
            },
        );
        session.active = true;
        self.begin_drag(session, cx);
    }

    pub(crate) fn start_event_resize_bottom(
        &mut self,
        event: CalendarEvent,
        display_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let target_end_min = event.end_min;
        let mut session = DragSession::new(
            ev.position,
            ev.modifiers.alt,
            DragKind::ResizeBottom {
                event,
                display_date,
                target_end_min,
            },
        );
        session.active = true;
        self.begin_drag(session, cx);
    }

    pub(crate) fn start_allday_move_drag(
        &mut self,
        event_id: &str,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(event) = self.events.iter().find(|e| e.id == event_id).cloned() else {
            return;
        };
        let days = self.visible_days();
        let bounds = self.allday_bounds.get();
        let local_x = f32::from(ev.position.x - bounds.origin.x);
        let idx = x_to_day_index(local_x, f32::from(bounds.size.width), days.len());
        let clicked_day = days.get(idx).copied().unwrap_or(event.start_date);
        let grab_day_offset = (clicked_day - event.start_date).num_days().max(0);
        let target_start_date = event.start_date;
        let target_end_date = event.end_date.max(event.start_date);
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::MoveAllDay {
                    event,
                    grab_day_offset,
                    target_start_date,
                    target_end_date,
                },
            ),
            cx,
        );
    }

    pub(crate) fn start_allday_resize_drag(
        &mut self,
        event_id: &str,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(event) = self.events.iter().find(|e| e.id == event_id).cloned() else {
            return;
        };
        let target_end_date = event.end_date.max(event.start_date);
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::ResizeAllDayRight {
                    event,
                    target_end_date,
                },
            ),
            cx,
        );
    }

    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.liquid_pill.trigger_retract();
            cx.notify();
        }
    }

    /// 60fps 轻量边缘自动滚动循环：仅在存在活跃拖拽时运转，拖拽结束立即退出零消耗。
    fn ensure_autoscroll_loop(&mut self, cx: &mut Context<Self>) {
        if self.autoscroll_running {
            return;
        }
        self.autoscroll_running = true;
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(StdDuration::from_millis(16))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        let Some(session) = &this.drag else {
                            this.autoscroll_running = false;
                            return false;
                        };
                        if !session.supports_edge_autoscroll() {
                            return true;
                        }
                        let vp = this.grid_viewport_bounds.get();
                        let vp_top = f32::from(vp.origin.y);
                        let vp_bottom = vp_top + f32::from(vp.size.height);
                        let py = f32::from(session.current_pos.y);

                        let delta_y = if py < vp_top + AUTO_SCROLL_EDGE_PX && py > vp_top - 40.0 {
                            let ratio =
                                ((vp_top + AUTO_SCROLL_EDGE_PX - py) / AUTO_SCROLL_EDGE_PX)
                                    .clamp(0.15, 1.0);
                            ratio * 11.0
                        } else if py > vp_bottom - AUTO_SCROLL_EDGE_PX && py < vp_bottom + 40.0 {
                            let ratio =
                                ((py - (vp_bottom - AUTO_SCROLL_EDGE_PX)) / AUTO_SCROLL_EDGE_PX)
                                    .clamp(0.15, 1.0);
                            -ratio * 11.0
                        } else {
                            0.0
                        };

                        if delta_y.abs() > 0.05 {
                            let cur = this.grid_scroll.offset();
                            let max_scroll =
                                (this.prefs.hour_height * 24.0 - f32::from(vp.size.height))
                                    .max(0.0);
                            let next_y = (f32::from(cur.y) + delta_y).clamp(-max_scroll, 0.0);
                            let applied_delta = next_y - f32::from(cur.y);
                            if applied_delta.abs() > 0.01 {
                                this.grid_scroll.set_offset(point(cur.x, px(next_y)));
                                let mut cb = this.grid_content_bounds.get();
                                cb.origin.y += px(applied_delta);
                                this.grid_content_bounds.0.set(cb);
                                this.reproject_drag_target();
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn reproject_drag_target(&mut self) {
        let days = self.visible_days();
        if days.is_empty() {
            return;
        }
        let hour_h = self.prefs.hour_height;
        let content = self.grid_content_bounds.get();
        let viewport = self.grid_viewport_bounds.get();
        let allday = self.allday_bounds.get();

        let Some(session) = &mut self.drag else {
            return;
        };
        if !session.active {
            return;
        }
        let pos = session.current_pos;
        let step = session.step_mins();
        let local_x = f32::from(pos.x - content.origin.x);
        let local_y = f32::from(pos.y - content.origin.y);
        let content_w = f32::from(content.size.width);

        match &mut session.kind {
            DragKind::MoveEvent {
                event,
                grab_offset_mins,
                target_date,
                target_start_min,
                target_end_min,
                ..
            } => {
                let col = x_to_day_index(local_x, content_w, days.len());
                *target_date = days[col];
                let pointer_mins = y_to_exact_minutes(local_y, hour_h);
                let desired_start = (pointer_mins - *grab_offset_mins).round() as i32;
                let (s, e) = clamp_move_range(desired_start, event.duration_mins(), step);
                *target_start_min = s;
                *target_end_min = e;
            }
            DragKind::ResizeTop {
                event,
                target_start_min,
                ..
            } => {
                let raw = y_to_minutes(local_y, hour_h, step);
                *target_start_min = compute_resize_top(event.end_min, raw);
            }
            DragKind::ResizeBottom {
                event,
                target_end_min,
                ..
            } => {
                let raw = y_to_minutes(local_y, hour_h, step);
                *target_end_min = compute_resize_bottom(event.start_min, raw);
            }
            DragKind::CreateTimed { current_min, .. } => {
                *current_min = y_to_minutes(local_y, hour_h, step);
            }
            DragKind::MoveAllDay {
                event,
                grab_day_offset,
                target_start_date,
                target_end_date,
            } => {
                let ax = f32::from(pos.x - allday.origin.x);
                let col = x_to_day_index(ax, f32::from(allday.size.width), days.len());
                let span = (event.end_date - event.start_date).num_days().max(0);
                let next_start = days[col] - Duration::days(*grab_day_offset);
                *target_start_date = next_start;
                *target_end_date = next_start + Duration::days(span);
            }
            DragKind::ResizeAllDayRight {
                event,
                target_end_date,
            } => {
                let ax = f32::from(pos.x - allday.origin.x);
                let col = x_to_day_index(ax, f32::from(allday.size.width), days.len());
                *target_end_date = compute_allday_span_resize(event.start_date, days[col]);
            }
            DragKind::ScheduleTodo { hover_slot, .. } => {
                let inside_grid = pos.x >= content.origin.x
                    && pos.x <= content.origin.x + content.size.width
                    && pos.y >= viewport.origin.y
                    && pos.y <= viewport.origin.y + viewport.size.height;
                if inside_grid && self.prefs.view_mode == ViewMode::Grid {
                    let col = x_to_day_index(local_x, content_w, days.len());
                    let start = y_to_minutes(local_y, hour_h, step).min(23 * 60);
                    *hover_slot = Some((days[col], start));
                } else {
                    *hover_slot = None;
                }
            }
        }
    }

    fn on_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &mut self.drag else {
            return;
        };
        if !ev.dragging() {
            self.drag = None;
            self.liquid_pill.trigger_retract();
            cx.notify();
            return;
        }
        session.update_pointer(ev.position, ev.modifiers.alt);
        if session.active {
            self.reproject_drag_target();
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        ev: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.drag.take() else {
            return;
        };
        if !session.active {
            // 未超过 4px 死区：卡片本体单击 → 贴靠卡片旁弹出轻浮层编辑
            match session.kind {
                DragKind::MoveEvent { event, .. } | DragKind::MoveAllDay { event, .. } => {
                    self.open_edit_event(&event.id, Some(ev.position), window, cx);
                }
                _ => cx.notify(),
            }
            return;
        }
        self.liquid_pill.trigger_retract();

        let step = session.step_mins();
        match session.kind {
            DragKind::MoveEvent {
                mut event,
                display_date,
                target_date,
                target_start_min,
                target_end_min,
                ..
            } => {
                let delta_days = (target_date - display_date).num_days();
                if delta_days != 0
                    || event.start_min != target_start_min
                    || event.end_min != target_end_min
                {
                    if event.recurrence.is_recurring() {
                        event.start_date += Duration::days(delta_days);
                        event.end_date += Duration::days(delta_days);
                    } else {
                        event.start_date = target_date;
                        event.end_date = target_date;
                    }
                    event.start_min = target_start_min;
                    event.end_min = target_end_min;
                    self.last_dragged_event_id = Some(event.id.clone());
                    self.commit_event_change("移动日程", event, cx);
                }
            }
            DragKind::ResizeTop {
                mut event,
                target_start_min,
                ..
            } => {
                if event.start_min != target_start_min {
                    event.start_min = target_start_min;
                    self.last_dragged_event_id = Some(event.id.clone());
                    self.commit_event_change("调整时长", event, cx);
                }
            }
            DragKind::ResizeBottom {
                mut event,
                target_end_min,
                ..
            } => {
                if event.end_min != target_end_min {
                    event.end_min = target_end_min;
                    self.last_dragged_event_id = Some(event.id.clone());
                    self.commit_event_change("调整时长", event, cx);
                }
            }
            DragKind::CreateTimed {
                date,
                anchor_min,
                current_min,
            } => {
                let (s, e) = compute_drag_create_range(anchor_min, current_min, step);
                self.open_new_event(date, s, e, Some(ev.position), window, cx);
            }
            DragKind::MoveAllDay {
                mut event,
                target_start_date,
                target_end_date,
                ..
            } => {
                if event.start_date != target_start_date || event.end_date != target_end_date {
                    event.start_date = target_start_date;
                    event.end_date = target_end_date;
                    self.commit_event_change("移动全天日程", event, cx);
                }
            }
            DragKind::ResizeAllDayRight {
                mut event,
                target_end_date,
            } => {
                if event.end_date != target_end_date {
                    event.end_date = target_end_date;
                    self.commit_event_change("调整跨天长度", event, cx);
                }
            }
            DragKind::ScheduleTodo { todo, hover_slot } => {
                if let Some((day, start_min)) = hover_slot {
                    self.schedule_todo_at(&todo.id, day, start_min, cx);
                }
            }
        }
        cx.notify();
    }

    // ───────────────────────── 键盘快捷键 ─────────────────────────

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.onboarding_open {
            match ev.keystroke.key.as_str() {
                "escape" => self.finish_onboarding(cx),
                "enter" | "right" => {
                    if self.onboarding_step < 2 {
                        self.set_onboarding_step(self.onboarding_step + 1, cx);
                    } else {
                        self.finish_onboarding(cx);
                    }
                }
                "left" => {
                    if self.onboarding_step > 0 {
                        self.set_onboarding_step(self.onboarding_step - 1, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        if ev.keystroke.key == "escape" {
            if self.drag.is_some() {
                self.cancel_drag(cx);
                self.flash_hint(UiText::of(self.prefs.lang).hint_drag_cancelled, cx);
                return;
            }
            if self.prefs_window_open {
                self.close_settings_window(window, cx);
                return;
            }
            if self.nl_mode != NlMode::Idle {
                self.close_nl_composer(window, cx);
                return;
            }
            if self.lang_reel_open {
                self.lang_reel_open = false;
                cx.notify();
                return;
            }
            if self.settings_open {
                self.close_settings_menu(window, cx);
                return;
            }
            if self.draft.is_some() {
                self.close_draft(window, cx);
                return;
            }
            if self.screen_time.inspected.is_some() {
                self.close_screen_time_inspector(cx);
                return;
            }
            if self.screen_time.bucket_menu_open {
                self.screen_time.bucket_menu_open = false;
                cx.notify();
                return;
            }
            if self.span_menu_open {
                self.span_menu_open = false;
                cx.notify();
                return;
            }
            if self.agenda_peek.take().is_some() {
                cx.notify();
                return;
            }
        }

        if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
            && ev.keystroke.key == "k"
            && self.draft.is_none()
        {
            if self.nl_mode == NlMode::Composing {
                self.close_nl_composer(window, cx);
            } else {
                self.open_nl_composer(window, cx);
            }
            return;
        }

        let input_focused = self.draft.is_some()
            || self.nl_mode == NlMode::Composing
            || self.todo_input.read(cx).focus_handle(cx).is_focused(window);
        if input_focused {
            return;
        }

        if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform {
            match ev.keystroke.key.as_str() {
                "," => {
                    if self.prefs_window_open {
                        self.close_settings_window(window, cx);
                    } else {
                        self.open_settings_window(window, cx);
                    }
                }
                "d" => self.toggle_dark_mode(window, cx),
                "z" if ev.keystroke.modifiers.shift => self.redo(cx),
                "z" => self.undo(cx),
                "y" => self.redo(cx),
                _ => {}
            }
            return;
        }

        match ev.keystroke.key.as_str() {
            "t" => self.jump_today(cx),
            "n" => {
                if self.prefs.view_mode == ViewMode::ScreenTime {
                    self.set_view_mode(ViewMode::Grid, cx);
                }
                let start = ((self.now_mins / 60) + 1).clamp(8, 22) * 60;
                self.open_new_event(self.selected_date, start, start + 60, None, window, cx);
            }
            "left" => self.shift_window(-1, cx),
            "right" => self.shift_window(1, cx),
            "[" => {
                self.prefs.sidebar_open = !self.prefs.sidebar_open;
                self.store.save_prefs(&self.prefs);
                cx.notify();
            }
            "]" => {
                self.prefs.todo_open = !self.prefs.todo_open;
                self.store.save_prefs(&self.prefs);
                cx.notify();
            }
            "1" => {
                if self.prefs.view_mode == ViewMode::ScreenTime {
                    self.set_screen_time_range(ScreenTimeRange::Day, cx);
                } else {
                    self.set_days_count_with_hud(1, true, cx);
                }
            }
            "2" if self.prefs.view_mode == ViewMode::ScreenTime => {
                self.set_screen_time_range(ScreenTimeRange::Week, cx);
            }
            "3" => {
                if self.prefs.view_mode == ViewMode::ScreenTime {
                    self.set_screen_time_range(ScreenTimeRange::Month, cx);
                } else {
                    self.set_days_count_with_hud(3, true, cx);
                }
            }
            "4" if self.prefs.view_mode == ViewMode::ScreenTime => {
                self.set_screen_time_range(ScreenTimeRange::Year, cx);
            }
            "5" if self.prefs.view_mode != ViewMode::ScreenTime => {
                self.set_days_count_with_hud(5, true, cx);
            }
            "7" if self.prefs.view_mode != ViewMode::ScreenTime => {
                self.set_days_count_with_hud(7, true, cx);
            }
            "8" if self.prefs.view_mode != ViewMode::ScreenTime => {
                self.set_days_count_with_hud(8, true, cx);
            }
            _ => {}
        }
    }

    // ───────────────────────── 顶栏与次顶栏 ─────────────────────────

    fn render_title_bar(
        &self,
        settings_open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pending_todos = self.todos.iter().filter(|t| !t.completed).count();

        TitleBar::new()
            .bg(pal.bg_chrome)
            .border_b_1()
            .border_color(pal.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .pr_2()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                // 左上角按钮组必须 `.occlude()`，防止 Windows TitleBar 的 HTCAPTION 吞掉点击
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .occlude()
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .child(
                                        Button::new("toggle-left-sidebar")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::PanelLeft)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.prefs.sidebar_open = !this.prefs.sidebar_open;
                                                this.store.save_prefs(&this.prefs);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("quick-create-event")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                if this.nl_mode == NlMode::Composing {
                                                    this.close_nl_composer(window, cx);
                                                } else {
                                                    this.open_nl_composer(window, cx);
                                                }
                                            })),
                                    )
                                    .when(self.history.can_undo(), |el| {
                                        el.child(
                                            Button::new("toolbar-undo")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::Undo2)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.undo(cx)
                                                })),
                                        )
                                    })
                                    .when(self.history.can_redo(), |el| {
                                        el.child(
                                            Button::new("toolbar-redo")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::Redo2)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.redo(cx)
                                                })),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .ml_1()
                                    .items_center()
                                    .gap(px(5.5))
                                    .child(
                                        img(APP_ICON_ASSET)
                                            .w(px(16.0))
                                            .h(px(16.0))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(pal.text_muted)
                                            .child("Day0"),
                                    ),
                            ),
                    )
                    .child(
                        // 右上角按钮组同样 `.occlude()`，保留眼睛 + 待办 + 双横线设置
                        h_flex()
                            .gap_1()
                            .items_center()
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default();
                            })
                            .child(
                                Button::new("toggle-focus-mask")
                                    .ghost()
                                    .xsmall()
                                    .icon(if self.prefs.focus_mask {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prefs.focus_mask = !this.prefs.focus_mask;
                                        this.store.save_prefs(&this.prefs);
                                        let txt = UiText::of(this.prefs.lang);
                                        this.flash_hint(
                                            if this.prefs.focus_mask {
                                                txt.hint_focus_on
                                            } else {
                                                txt.hint_focus_off
                                            },
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                div()
                                    .id("toggle-todo-drawer")
                                    .cursor_pointer()
                                    .occlude()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_2()
                                    .h(px(24.0))
                                    .rounded(px(6.0))
                                    .bg(if self.prefs.todo_open {
                                        pal.bg_pill
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.prevent_default();
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prefs.todo_open = !this.prefs.todo_open;
                                        this.store.save_prefs(&this.prefs);
                                        cx.notify();
                                    }))
                                    .child(
                                        Icon::new(IconName::ListTodo)
                                            .xsmall()
                                            .text_color(if self.prefs.todo_open {
                                                pal.text_primary
                                            } else {
                                                pal.text_secondary
                                            }),
                                    )
                                    .when(pending_todos > 0, |el| {
                                        el.child(self.numeric_rolls.render(
                                            "tb-todo-cnt",
                                            &format!("{pending_todos}"),
                                            pending_todos as i32,
                                            12.0,
                                            16.0,
                                            gpui::FontWeight::MEDIUM,
                                            pal.text_secondary,
                                            cx.reduce_motion(),
                                            window,
                                        ))
                                    }),
                            )
                            .child(self.render_settings_trigger(
                                settings_open_t,
                                pal,
                                window,
                                cx,
                            )),
                    ),
            )
    }

    fn render_sub_header(
        &self,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let header_date = self.selected_date;
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let is_st = self.prefs.view_mode == ViewMode::ScreenTime;
        let (title_text, sub_text, show_today_badge) = if is_st {
            self.screen_time_header_meta()
        } else {
            (
                format!(
                    "{}年{}月{}日",
                    header_date.year(),
                    header_date.month(),
                    header_date.day()
                ),
                weekday_long(header_date, lang).to_string(),
                header_date == self.today,
            )
        };

        let mode_target = match self.prefs.view_mode {
            ViewMode::Grid => 0.0_f32,
            ViewMode::Agenda => 1.0_f32,
            ViewMode::ScreenTime => 2.0_f32,
        };
        let mode_slide = spring(
            "day0-view-mode-pill",
            mode_target,
            SPRING_CONTROL,
            window,
            cx,
        );
        let st_range_target = match self.prefs.screen_time_range {
            ScreenTimeRange::Day => 0.0_f32,
            ScreenTimeRange::Week => 1.0_f32,
            ScreenTimeRange::Month => 2.0_f32,
            ScreenTimeRange::Year => 3.0_f32,
        };
        let st_range_slide = spring(
            "day0-st-range-pill",
            st_range_target,
            SPRING_CONTROL,
            window,
            cx,
        );

        let can_go_next = !is_st || self.screen_time_can_go_next();
        let nav_pill = h_flex()
            .h(px(28.0))
            .px(px(2.0))
            .items_center()
            .rounded(px(999.0))
            .bg(pal.bg_pill)
            .border_1()
            .border_color(pal.border)
            .child(
                div()
                    .id("nav-prev")
                    .w(px(26.0))
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(pal.bg_pill_active))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shift_window(-1, cx);
                    }))
                    .child(
                        Icon::new(IconName::ChevronLeft)
                            .xsmall()
                            .text_color(pal.text_secondary),
                    ),
            )
            .child(
                div()
                    .id("nav-today")
                    .px_2p5()
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .hover(|s| s.bg(pal.bg_pill_active))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.jump_today(cx);
                    }))
                    .child(txt.today),
            )
            .child(
                div()
                    .id("nav-next")
                    .w(px(26.0))
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!can_go_next, |el| el.opacity(0.32))
                    .when(can_go_next, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(pal.bg_pill_active))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shift_window(1, cx);
                            }))
                    })
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .xsmall()
                            .text_color(pal.text_secondary),
                    ),
            );

        h_flex()
            .w_full()
            .h(px(58.0))
            .px_4()
            .gap_3()
            .items_center()
            .justify_between()
            .bg(pal.bg_window)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.0))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_base()
                                    .font_bold()
                                    .text_color(pal.text_primary)
                                    .child(title_text),
                            )
                            .when(show_today_badge, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_2()
                                        .py(px(1.5))
                                        .rounded(px(999.0))
                                        .bg(pal.bg_pill)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_secondary)
                                        .child(txt.today),
                                )
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(pal.text_secondary)
                            .child(sub_text),
                    ),
            )
            // 顶栏中央三态分段胶囊：[ 网格 | 议程 | 屏幕时间 ]（左右均等 flex_1 保证永不偏移）
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .w(px(164.0))
                    .h(px(28.0))
                    .p(px(2.0))
                    .rounded(px(999.0))
                    .bg(pal.bg_pill)
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .absolute()
                            .top(px(2.0))
                            .left(px(2.0 + mode_slide.clamp(0.0, 2.0) * 52.67))
                            .w(px(52.67))
                            .h(px(22.0))
                            .rounded(px(999.0))
                            .bg(pal.bg_pill_active)
                            .shadow_xs(),
                    )
                    .child(
                        div()
                            .id("mode-grid")
                            .relative()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_view_mode(ViewMode::Grid, cx);
                            }))
                            .child(
                                Icon::new(IconName::Columns3)
                                    .xsmall()
                                    .text_color(if self.prefs.view_mode == ViewMode::Grid {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("mode-agenda")
                            .relative()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_view_mode(ViewMode::Agenda, cx);
                            }))
                            .child(
                                Icon::new(IconName::List)
                                    .xsmall()
                                    .text_color(if self.prefs.view_mode == ViewMode::Agenda {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("mode-screen-time")
                            .relative()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_view_mode(ViewMode::ScreenTime, cx);
                            }))
                            .child(
                                Icon::new(IconName::Activity)
                                    .xsmall()
                                    .text_color(if self.prefs.view_mode == ViewMode::ScreenTime {
                                        pal.today_badge_bg
                                    } else {
                                        pal.text_muted
                                    }),
                            ),
                    ),
            )
            // 顶栏右侧模式专属控件组（与左侧同占 flex_1，保证中央三态胶囊绝对居中不跳动）
            .child(if is_st {
                let show_bucket = self.prefs.screen_time_range == ScreenTimeRange::Week;
                let bucket_label = if self.prefs.screen_time_bucket_mins >= 60 {
                    "1 h".to_string()
                } else {
                    format!("{} min", self.prefs.screen_time_bucket_mins)
                };
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    // 日 | 周 | 月 | 年 四态切换胶囊
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .w(px(164.0))
                            .h(px(28.0))
                            .p(px(2.0))
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                div()
                                    .absolute()
                                    .top(px(2.0))
                                    .left(px(2.0 + st_range_slide.clamp(0.0, 3.0) * 39.5))
                                    .w(px(39.5))
                                    .h(px(22.0))
                                    .rounded(px(999.0))
                                    .bg(pal.bg_pill_active)
                                    .shadow_xs(),
                            )
                            .children(
                                [
                                    (ScreenTimeRange::Day, txt.st_day),
                                    (ScreenTimeRange::Week, txt.st_week),
                                    (ScreenTimeRange::Month, txt.st_month),
                                    (ScreenTimeRange::Year, txt.st_year),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(idx, (range, label))| {
                                    let active = self.prefs.screen_time_range == range;
                                    div()
                                        .id(("st-range", idx))
                                        .relative()
                                        .flex_1()
                                        .h_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(if active {
                                            pal.text_primary
                                        } else {
                                            pal.text_muted
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_screen_time_range(range, cx);
                                        }))
                                        .child(label)
                                }),
                            ),
                    )
                    // 分桶粒度触发胶囊（仅周视图展示，日视图由顶部「合并」控制条管理）
                    .when(show_bucket, |row| {
                        row.child(
                            div()
                                .id("st-bucket-trigger")
                                .flex_shrink_0()
                                .h(px(28.0))
                                .px_2p5()
                                .rounded(px(999.0))
                                .bg(pal.bg_pill)
                                .border_1()
                                .border_color(if self.screen_time.bucket_menu_open {
                                    pal.today_badge_bg.alpha(0.55)
                                } else {
                                    pal.border
                                })
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(pal.bg_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.screen_time.bucket_menu_open =
                                        !this.screen_time.bucket_menu_open;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_primary)
                                        .child(bucket_label),
                                )
                                .child(
                                    Icon::new(IconName::ChevronsUpDown)
                                        .size(px(11.5))
                                        .text_color(pal.text_muted),
                                ),
                        )
                    })
                    .child(nav_pill)
            } else {
                let compare_on =
                    self.prefs.grid_compare_screen_time && self.screen_time.is_connected();
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    // 网格模式专属「对照」分轨开关（左规划 / 右屏幕时间轨迹）
                    .when(self.prefs.view_mode == ViewMode::Grid, |el| {
                        el.child(
                            div()
                                .id("grid-compare-st-toggle")
                                .h(px(28.0))
                                .px_2p5()
                                .rounded(px(999.0))
                                .bg(if compare_on {
                                    pal.today_badge_bg.alpha(if self.prefs.dark_mode {
                                        0.20
                                    } else {
                                        0.12
                                    })
                                } else {
                                    pal.bg_pill
                                })
                                .border_1()
                                .border_color(if compare_on {
                                    pal.today_badge_bg.alpha(0.45)
                                } else {
                                    pal.border
                                })
                                .hover(|s| {
                                    s.bg(if compare_on {
                                        pal.today_badge_bg.alpha(if self.prefs.dark_mode {
                                            0.26
                                        } else {
                                            0.18
                                        })
                                    } else {
                                        pal.bg_hover
                                    })
                                })
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_grid_compare_screen_time(cx);
                                }))
                                .child(
                                    Icon::new(IconName::Columns2)
                                        .size(px(12.5))
                                        .text_color(if compare_on {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_secondary
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(if compare_on {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_primary
                                        })
                                        .child(txt.st_compare),
                                ),
                        )
                    })
                    .child(nav_pill)
                    .child({
                        let reduce = cx.reduce_motion();
                        let span_label = UiText::span_trigger_label(lang, self.prefs.days_count);
                        let target_trig_w =
                            (estimate_pill_width(&span_label, 12.0, 10.0) + 17.0).max(58.0);
                        let trig_w = if reduce {
                            target_trig_w
                        } else {
                            spring(
                                "day0-span-trigger-w",
                                target_trig_w,
                                SPRING_CONTROL,
                                window,
                                cx,
                            )
                            .max(54.0)
                        };
                        let rolled_span = self.numeric_rolls.render(
                            "toolbar-days-span",
                            &span_label,
                            self.prefs.days_count as i32,
                            12.0,
                            16.0,
                            FontWeight::MEDIUM,
                            pal.text_primary,
                            reduce,
                            window,
                        );
                        div()
                            .id("days-span-trigger")
                            .w(px(trig_w))
                            .h(px(28.0))
                            .px_2p5()
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .border_1()
                            .border_color(if self.span_menu_open {
                                pal.today_badge_bg.alpha(0.55)
                            } else {
                                pal.border
                            })
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(|s| s.bg(pal.bg_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.span_menu_open = !this.span_menu_open;
                                if this.span_menu_open {
                                    this.span_menu_hover = DAY_SPAN_OPTIONS
                                        .iter()
                                        .position(|&n| n == this.prefs.days_count)
                                        .unwrap_or(0);
                                }
                                cx.notify();
                            }))
                            .child(rolled_span)
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .xsmall()
                                    .text_color(if self.span_menu_open {
                                        pal.today_badge_bg
                                    } else {
                                        pal.text_muted
                                    }),
                            )
                    })
                    .child(
                        h_flex()
                            .h(px(28.0))
                            .px_2p5()
                            .gap_2()
                            .items_center()
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                Icon::new(IconName::MoveHorizontal)
                                    .xsmall()
                                    .text_color(pal.text_muted),
                            )
                            .child(div().w(px(72.0)).child(Slider::new(&self.zoom_slider))),
                    )
            })
    }

    fn render_span_menu(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let reduce = cx.reduce_motion();
        let over_y = spring(
            "day0-span-menu-over",
            self.span_menu_hover as f32 * 30.0,
            SPRING_OVER,
            window,
            cx,
        );
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - open_t.clamp(0.0, 1.0)) * -8.0
        };
        let opacity = if reduce {
            if self.span_menu_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.85, open_t.clamp(0.0, 1.0))
        };

        div()
            .id("span-menu-backdrop")
            .absolute()
            .inset_0()
            .when(self.span_menu_open, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.span_menu_open = false;
                        cx.notify();
                    }),
                )
            })
            .child(
                div()
                    .id("span-menu-card")
                    .absolute()
                    .top(px(86.0 + slide_y))
                    .right(px(116.0))
                    .w(px(100.0))
                    .p(px(5.0))
                    .rounded(px(14.0))
                    .bg(pal.bg_elevated)
                    .border_1()
                    .border_color(pal.border)
                    .shadow_lg()
                    .opacity(opacity)
                    .when(self.span_menu_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            // 复用 LangReel 同款 220ms 跟手滑动悬停高亮条
                            .child(
                                div()
                                    .absolute()
                                    .top(px(over_y))
                                    .left_0()
                                    .right_0()
                                    .h(px(28.0))
                                    .rounded(px(8.0))
                                    .bg(pal.bg_hover),
                            )
                            .child(v_flex().relative().gap(px(2.0)).children(
                                DAY_SPAN_OPTIONS.into_iter().enumerate().map(|(idx, n)| {
                                    let active = self.prefs.days_count == n;
                                    let label = UiText::span_option_label(self.prefs.lang, n);
                                    div()
                                        .id(("span-opt", n))
                                        .h(px(28.0))
                                        .px_2p5()
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .cursor_pointer()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_primary)
                                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                            if this.span_menu_hover != idx {
                                                this.span_menu_hover = idx;
                                                cx.notify();
                                            }
                                        }))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_days_count_with_hud(n, true, cx);
                                        }))
                                        .child(label)
                                        .when(active, |el| {
                                            el.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(12.0))
                                                    .text_color(pal.today_badge_bg),
                                            )
                                        })
                                }),
                            )),
                    ),
            )
    }
}

impl Focusable for Day0App {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Day0App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_active_screen_time_loaded();
        let pal = Day0Palette::for_mode(self.prefs.dark_mode);

        let left_w = spring(
            "day0-left-sidebar-w",
            if self.prefs.sidebar_open { 228.0 } else { 0.0 },
            SPRING_PANEL,
            window,
            cx,
        );
        let right_w = spring(
            "day0-right-todo-w",
            if self.prefs.todo_open { 296.0 } else { 0.0 },
            SPRING_PANEL,
            window,
            cx,
        );
        let popover_open = spring(
            "day0-popover-open",
            if self.draft.is_some() { 1.0_f32 } else { 0.0_f32 },
            SPRING_REEL,
            window,
            cx,
        );
        let settings_open_t = spring(
            "day0-settings-open",
            if self.settings_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let span_open_t = spring(
            "day0-span-menu-open",
            if self.span_menu_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let st_bucket_open_t = spring(
            "day0-st-bucket-open",
            if self.screen_time.bucket_menu_open {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_CONTROL,
            window,
            cx,
        );
        let prefs_open_t = spring(
            "day0-prefs-window-open",
            if self.prefs_window_open { 1.0_f32 } else { 0.0_f32 },
            PREFS_OPEN_SPRING,
            window,
            cx,
        );
        let st_popover_open_t = spring(
            "day0-st-popover-open",
            if self.screen_time.inspected.is_some() {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_REEL,
            window,
            cx,
        );
        let nl_open_t = spring(
            "day0-nl-composer-open",
            if self.nl_mode == NlMode::Composing {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_REEL,
            window,
            cx,
        );

        let avail_w = (f32::from(window.viewport_size().width) - left_w - right_w).max(320.0);
        let draft_clone = self.draft.clone();
        let active_cursor = self.drag.as_ref().and_then(DragSession::active_cursor);
        let todo_ghost = self.render_floating_todo_ghost(pal);
        let st_popover = self.render_screen_time_popover(st_popover_open_t, pal, window, cx);
        let onboarding_overlay = self.render_onboarding_overlay(pal, window, cx);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.bg_window)
            .text_color(pal.text_primary)
            .when_some(active_cursor, |el, c| el.cursor(c))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.drag.is_some() {
                        this.cancel_drag(cx);
                        this.flash_hint("已取消拖拽", cx);
                    }
                }),
            )
            .child(self.render_title_bar(settings_open_t, pal, window, cx))
            .child(self.render_sub_header(pal, window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .when(left_w > 0.5, |el| {
                        el.child(self.render_left_sidebar(pal, left_w, cx))
                    })
                    .child(match self.prefs.view_mode {
                        ViewMode::Grid => self
                            .render_calendar_grid(avail_w, pal, window, cx)
                            .into_any_element(),
                        ViewMode::Agenda => {
                            self.render_agenda_view(pal, window, cx).into_any_element()
                        }
                        ViewMode::ScreenTime => self
                            .render_screen_time_view(avail_w, pal, window, cx)
                            .into_any_element(),
                    })
                    .when(right_w > 0.5, |el| {
                        el.child(self.render_todo_drawer(pal, right_w, cx))
                    }),
            )
            .when_some(active_cursor, |el, c| {
                el.child(
                    div()
                        .id("day0-active-drag-layer")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor(c)
                        .on_mouse_move(cx.listener(Self::on_mouse_move))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.cancel_drag(cx);
                                this.flash_hint(
                                    UiText::of(this.prefs.lang).hint_drag_cancelled,
                                    cx,
                                );
                            }),
                        ),
                )
            })
            .when(self.span_menu_open || span_open_t > 0.03, |el| {
                el.child(self.render_span_menu(span_open_t, pal, window, cx))
            })
            .when(
                self.screen_time.bucket_menu_open || st_bucket_open_t > 0.03,
                |el| el.child(self.render_st_bucket_menu(st_bucket_open_t, pal, cx)),
            )
            .when_some(st_popover, |el, pop| el.child(pop))
            .when(self.settings_open, |el| {
                el.child(self.render_settings_menu(settings_open_t, pal, window, cx))
            })
            .when(self.prefs_window_open, |el| {
                el.child(self.render_settings_window(prefs_open_t, pal, window, cx))
            })
            .when_some(todo_ghost, |el, ghost| el.child(ghost))
            .when_some(draft_clone, |el, draft| {
                el.child(self.render_event_popover(&draft, popover_open, pal, window, cx))
            })
            .when(self.nl_mode == NlMode::Picking, |el| {
                el.child(self.render_nl_picking_bar(pal, cx))
            })
            .when(self.nl_mode == NlMode::Composing, |el| {
                el.child(self.render_nl_composer_modal(nl_open_t, pal, window, cx))
            })
            .when_some(onboarding_overlay, |el, ob| el.child(ob))
            .when_some(self.status_hint.clone(), |el, msg| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(if self.nl_mode == NlMode::Picking {
                            66.0
                        } else {
                            18.0
                        }))
                        .left(relative(0.5))
                        .ml(px(-125.0))
                        .w(px(250.0))
                        .py_1p5()
                        .px_3()
                        .rounded(px(999.0))
                        .bg(pal.text_primary)
                        .text_color(pal.bg_window)
                        .text_xs()
                        .font_medium()
                        .shadow_md()
                        .flex()
                        .justify_center()
                        .child(msg),
                )
            })
    }
}

/// 按自然月偏移日期并自动将月末对齐至目标月最大天数（供屏幕时间月/年视图翻页复用）。
fn shift_months(date: NaiveDate, delta_months: i32) -> NaiveDate {
    let total = date.year() * 12 + (date.month() as i32 - 1) + delta_months;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    let mut d = date.day();
    while d > 1 {
        if let Some(res) = NaiveDate::from_ymd_opt(y, m, d) {
            return res;
        }
        d -= 1;
    }
    NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(date)
}
