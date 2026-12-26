use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::{Duration as StdDuration, Instant};

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike, Weekday};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext, BoxShadow, Context, Entity, FocusHandle,
    Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PinchEvent, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, TouchPhase, Window, WindowBackgroundAppearance, div, img, point,
    prelude::FluentBuilder, px, rgb,
};
use crate::kit::{
    Icon, Sizable, StyledExt, Theme, ThemeMode, TitleBar,
    button::{Button, ButtonVariants},
    h_flex,
    input::{InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
    spring, v_flex,
};
use gpui_kit_assets::IconName;

use day0_core::backup::{
    BackupConfig, BackupEnvelope, BackupInterval, RestoreMode, ServerSyncDecision,
    build_backup_envelope_with_screen_time, compute_data_fingerprint,
    compute_screen_time_checksum, decide_server_sync, serialize_backup_envelope,
};
use day0_core::google_cal::{GoogleCalendarConfig, IcsFeedConfig, event_to_gcal_payload};
use day0_core::history::{HistoryStack, UndoAction};
use day0_core::icloud_cal::ICloudCalendarConfig;
use day0_core::layout::{
    AllDaySpan, MonthWeekLayout, PlacedGridBlock, YearCalendarIndex, build_year_index,
    clamp_move_range_max, compute_allday_span_resize, compute_drag_create_range_max,
    compute_resize_bottom_max, compute_resize_top, layout_day_timed, layout_day_timed_ext,
    month_grid_dates, x_to_day_index, y_to_exact_minutes_max, y_to_minutes_max,
};
use day0_core::model::{
    AppLang, AppPrefs, CalendarColor, CalendarEvent, CardStyle, ColorScheme, GridScrollStep,
    MAX_PREP_MINS, MonthAdjacentEvents, MonthPastEvents, MonthScrollDirection, MonthSortOrder,
    PrepKind, Recurrence, RecurrenceRule, ScreenTimeRange, TodoFilter, TodoItem, UiTheme, ViewMode,
    format_minutes, weekday_long,
};
use day0_core::recurrence::{
    RecurringMutationOp, RecurringMutationPlan, RecurringScope, plan_recurring_mutation,
};
use day0_core::nlp::{
    CandidateTier, NlTargetKind, NlTokenKind, ParsedSchedule, SlotCandidate, parse_nl_schedule,
    parse_nl_schedule_at, solve_candidates,
};
use day0_core::screen_time_sync::{ScreenTimeSyncSnapshot, merge_screen_time_snapshots};
use day0_core::storage::{
    Day0Store, default_data_dir, env_data_dir_override, set_custom_data_dir, verify_dir_writable,
};
use day0_core::sync_diff::{
    GlobalResolutionOverride, ResolutionRequest, SyncBaseSnapshot, SyncDiffReport,
    apply_sync_resolution, compute_sync_diff,
};

use crate::assets::APP_ICON_ASSET;
use crate::palette::Day0Palette;
use crate::ui::backup_sync::{
    BackupRuntime, LocalBackupEntry, PendingBackupRestore, PendingServerConflict,
    UploadServerError, build_desktop_screen_time_snapshot, fetch_latest_backup_from_server,
    fetch_server_head_rev, list_local_backup_snapshots, pick_backup_open_path,
    pick_backup_save_path, pick_folder_path, prune_local_backup_snapshots,
    read_and_verify_backup_file, resolve_backups_dir_for_db, upload_backup_to_server_checked,
    write_backup_to_path, write_local_backup_snapshot, write_local_backup_snapshot_with_screen_time,
};
use crate::ui::conflict_sheet::{CONFLICT_AMBER, CONFLICT_SHEET_SPRING};
use crate::ui::drag::{AUTO_SCROLL_EDGE_PX, BoundsTracker, DragKind, DragSession};
use crate::ui::editor::EventDraft;
use crate::ui::glass::{
    GlassColorBlob, glass_capsule_shadows, glass_panel_shadows, render_glass_ambient_layer,
    render_glass_top_rim,
};
use crate::ui::google_sync::{
    GoogleSyncRuntime, PullSyncResult, export_calendar_to_ics_file, push_gcal_delete,
    push_gcal_upsert, run_full_pull_sync, run_google_oauth_loopback,
};
use crate::ui::icloud_sync::{
    ICloudPullResult, ICloudSyncRuntime, connect_and_discover_icloud, pull_icloud_calendars,
    push_icloud_delete, push_icloud_upsert,
};
use crate::ui::i18n::UiText;
use crate::ui::liquid_pill::{CardFlowAnimator, LiquidPillState};
use crate::ui::weather::{
    DayMarkerPopover, WeatherRuntime, fetch_xiaomi_cities, fetch_xiaomi_forecast,
};
use crate::ui::updater::{
    CURRENT_VERSION, UPDATE_MODAL_SPRING, UpdateModalMode, UpdateRuntime,
};
use crate::ui::motion::{
    NumericRollBank, SPRING_CONTROL, SPRING_OVER, SPRING_PANEL, SPRING_REEL, estimate_pill_width,
    smoothstep,
};
use crate::ui::nl_composer::{
    NlMode, rewrite_buffer_phrase, rewrite_duration_phrase, rewrite_soft_cue,
};
use crate::ui::recurring_scope_sheet::{
    EventContextMenu, PendingRecurringAction, RECURRING_SHEET_SPRING,
};
use crate::ui::screen_time::ScreenTimeRuntime;
use crate::ui::month::WEEKDAY_HEADER_H;
use crate::ui::settings_menu::DENSITY_PRESETS;
use crate::ui::settings_window::{PREFS_OPEN_SPRING, SettingsTab};
use crate::ui::spatial_morph::{
    MorphRect, SpatialMorphState, compute_focal_rect, compute_grid_anchor_for_focal,
    interpolate_rect, month_underlay_rect, rubberband,
};
use crate::ui::view_menu::ViewMenuSub;

pub(crate) const TIME_GUTTER_W: f32 = 58.0;
pub(crate) const DAY_SPAN_OPTIONS: [usize; 6] = [1, 3, 5, 7, 8, 14];
pub(crate) const DEFAULT_HOUR_HEIGHT: f32 = 62.0;
pub(crate) const MIN_HOUR_HEIGHT: f32 = 32.0;
pub(crate) const MAX_HOUR_HEIGHT: f32 = 112.0;

#[cfg(target_os = "windows")]
fn win_build_number() -> u32 {
    #[repr(C)]
    struct RtlOsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(lp_version_information: *mut RtlOsVersionInfoW) -> i32;
    }

    let mut info = RtlOsVersionInfoW {
        dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0; 128],
    };
    unsafe {
        if RtlGetVersion(&mut info) == 0 {
            info.dw_build_number
        } else {
            0
        }
    }
}

#[cfg(target_os = "windows")]
fn sync_win_dwm_surface(dark: bool, extend_mica_frame: bool) {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct Margins {
        cx_left: i32,
        cx_right: i32,
        cy_top: i32,
        cy_bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, p_mar_inset: *const Margins) -> i32;
    }

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let title: Vec<u16> = "Day0".encode_utf16().chain(std::iter::once(0)).collect();
    let val: i32 = if dark { 1 } else { 0 };
    unsafe {
        let hwnd = FindWindowW(null_mut(), title.as_ptr());
        if !hwnd.is_null() {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&val as *const i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            );
            if extend_mica_frame {
                let m = Margins {
                    cx_left: -1,
                    cx_right: -1,
                    cy_top: -1,
                    cy_bottom: -1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &m);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn sync_win_dwm_surface(_dark: bool, _extend_mica_frame: bool) {}

#[cfg(target_os = "windows")]
pub(crate) fn win_supports_native_mica() -> bool {
    win_build_number() >= 22621
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn win_supports_native_mica() -> bool {
    false
}

fn apply_window_surface(dark: bool, ui_theme: UiTheme, window: &mut Window, cx: &mut App) {
    Theme::set_mode(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        cx,
    );
    if ui_theme == UiTheme::Glass && win_supports_native_mica() {
        // 仅在 Windows 11 22H2+ 启用原生 MicaAlt 云母（零拖动卡顿、严格贴合系统圆角边框无溢出）；
        // Windows 10 坚决不启用会触发拖动卡顿与外框毛玻璃溢出的旧版 Acrylic，改走纯 GPU 柔光玻璃材质。
        window.set_background_appearance(WindowBackgroundAppearance::MicaAltBackdrop);
        sync_win_dwm_surface(dark, true);
    } else {
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        sync_win_dwm_surface(dark, false);
    }
}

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

enum RemoteBackupOutcome {
    Skipped,
    UpToDate {
        rev: u64,
    },
    Pushed {
        rev: u64,
        st_checksum: Option<String>,
        synced_events: Vec<CalendarEvent>,
        synced_todos: Vec<TodoItem>,
    },
    AutoPull {
        remote_rev: u64,
        envelope: BackupEnvelope,
        local_st: Option<(ScreenTimeSyncSnapshot, String)>,
    },
    AutoMerge {
        remote_rev: u64,
        envelope: BackupEnvelope,
        diff: SyncDiffReport,
        local_st: Option<(ScreenTimeSyncSnapshot, String)>,
    },
    Conflict {
        remote_rev: u64,
        envelope: BackupEnvelope,
        diff: SyncDiffReport,
    },
    Failed(String),
}

struct BackupSyncJobOutput {
    local_written: bool,
    snapshots: Option<Vec<LocalBackupEntry>>,
    now_ts: i64,
    remote: RemoteBackupOutcome,
}

fn classify_remote_divergence(
    cfg: &BackupConfig,
    sync_base: Option<&SyncBaseSnapshot>,
    events: &[CalendarEvent],
    todos: &[TodoItem],
    remote_rev: u64,
    envelope: BackupEnvelope,
    local_st: Option<(ScreenTimeSyncSnapshot, String)>,
) -> RemoteBackupOutcome {
    let diff = compute_sync_diff(
        sync_base,
        events,
        todos,
        cfg.last_local_edit_ts,
        &envelope,
        remote_rev,
        cfg.last_remote_rev,
    );
    if diff.can_auto_merge {
        RemoteBackupOutcome::AutoMerge {
            remote_rev,
            envelope,
            diff,
            local_st,
        }
    } else {
        RemoteBackupOutcome::Conflict {
            remote_rev,
            envelope,
            diff,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_remote_3way_sync(
    cfg: &BackupConfig,
    events: &[CalendarEvent],
    todos: &[TodoItem],
    prefs: &AppPrefs,
    sync_base: Option<&SyncBaseSnapshot>,
    pre_serialized_json: Option<String>,
    local_fp_hex: &str,
    local_empty: bool,
    st_opt: Option<(ScreenTimeSyncSnapshot, String)>,
) -> RemoteBackupOutcome {
    let remote_head_rev = match fetch_server_head_rev(&cfg.server_url, &cfg.server_token) {
        Ok(rev) => rev,
        Err(e) => return RemoteBackupOutcome::Failed(e),
    };
    let has_fresh_st = st_opt
        .as_ref()
        .is_some_and(|(_, cs)| !cs.is_empty() && cs != &cfg.last_screen_time_checksum);
    match decide_server_sync(
        remote_head_rev,
        cfg.last_remote_rev,
        local_fp_hex,
        &cfg.last_synced_fingerprint,
        local_empty,
        has_fresh_st,
    ) {
        ServerSyncDecision::UpToDate => RemoteBackupOutcome::UpToDate {
            rev: remote_head_rev,
        },
        ServerSyncDecision::Push => {
            let json = match pre_serialized_json {
                Some(j) => j,
                None => match build_backup_envelope_with_screen_time(
                    events,
                    todos,
                    prefs,
                    &cfg.device_name,
                    st_opt.as_ref().map(|(st, _)| st.clone()),
                )
                .and_then(|env| serialize_backup_envelope(&env))
                {
                    Ok(j) => j,
                    Err(e) => return RemoteBackupOutcome::Failed(e),
                },
            };
            match upload_backup_to_server_checked(
                &cfg.server_url,
                &cfg.server_token,
                &json,
                Some(remote_head_rev),
            ) {
                Ok(new_rev) => RemoteBackupOutcome::Pushed {
                    rev: new_rev,
                    st_checksum: st_opt.map(|(_, cs)| cs),
                    synced_events: events.to_vec(),
                    synced_todos: todos.to_vec(),
                },
                Err(UploadServerError::Conflict { head_rev }) => {
                    let resolved_rev = if head_rev > 0 {
                        head_rev
                    } else {
                        fetch_server_head_rev(&cfg.server_url, &cfg.server_token).unwrap_or(0)
                    };
                    match fetch_latest_backup_from_server(&cfg.server_url, &cfg.server_token) {
                        Ok(envelope) => classify_remote_divergence(
                            cfg,
                            sync_base,
                            events,
                            todos,
                            resolved_rev,
                            envelope,
                            st_opt,
                        ),
                        Err(e) => RemoteBackupOutcome::Failed(e),
                    }
                }
                Err(UploadServerError::Failed(e)) => RemoteBackupOutcome::Failed(e),
            }
        }
        ServerSyncDecision::Pull => {
            match fetch_latest_backup_from_server(&cfg.server_url, &cfg.server_token) {
                Ok(envelope) => RemoteBackupOutcome::AutoPull {
                    remote_rev: remote_head_rev,
                    envelope,
                    local_st: st_opt,
                },
                Err(e) => RemoteBackupOutcome::Failed(e),
            }
        }
        ServerSyncDecision::Conflict => {
            match fetch_latest_backup_from_server(&cfg.server_url, &cfg.server_token) {
                Ok(envelope) => classify_remote_divergence(
                    cfg,
                    sync_base,
                    events,
                    todos,
                    remote_head_rev,
                    envelope,
                    st_opt,
                ),
                Err(e) => RemoteBackupOutcome::Failed(e),
            }
        }
    }
}

/// 零额外线程、零轮询的异步唤醒原语：后台 `ScreenTimeWorker` 写入结果后立即唤醒 GPUI 前台协程。
struct WakeSignal {
    signaled: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl WakeSignal {
    fn new() -> Self {
        Self {
            signaled: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn notify(&self) {
        self.signaled.store(true, Ordering::Release);
        if let Ok(mut guard) = self.waker.lock() {
            if let Some(w) = guard.take() {
                w.wake();
            }
        }
    }

    fn wait(self: &Arc<Self>) -> WakeWait {
        WakeWait {
            signal: Arc::clone(self),
        }
    }
}

struct WakeWait {
    signal: Arc<WakeSignal>,
}

impl Future for WakeWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if self.signal.signaled.swap(false, Ordering::AcqRel) {
            return Poll::Ready(());
        }
        if let Ok(mut guard) = self.signal.waker.lock() {
            *guard = Some(cx.waker().clone());
        }
        if self.signal.signaled.swap(false, Ordering::AcqRel) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

pub(crate) struct GridLayoutSnapshot {
    pub all_day_spans: Vec<AllDaySpan>,
    pub all_day_lanes: usize,
    pub day_blocks: Vec<Vec<PlacedGridBlock>>,
}

pub(crate) type GridLayoutCacheKey = (NaiveDate, usize, u64, u16, bool, u16);
pub(crate) type MonthLayoutCacheKey = (i32, u32, u64, u16, bool, u8, u8);
pub(crate) type SidebarDotsCacheKey = (NaiveDate, u64, u16);

pub struct Day0App {
    pub(crate) store: Day0Store,
    pub(crate) events: Vec<CalendarEvent>,
    pub(crate) todos: Vec<TodoItem>,
    /// 单调递增数据版本号：任何增删改自动递增，供全视图 O(1) 布局快照缓存与自动备份脏检测复用
    pub(crate) events_rev: u64,
    pub(crate) todos_rev: u64,
    pub(crate) last_backup_data_rev: u64,
    pub(crate) nl_debounce_gen: u64,
    pub(crate) month_drag_slot_cache: Option<(NaiveDate, u64, u16)>,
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
    pub(crate) view_menu_open: bool,
    pub(crate) view_menu_sub: Option<ViewMenuSub>,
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
    /// 关闭日程编辑浮层后的退场快照（仅在 `popover_open > 0.03` 的退场弹簧期间保留，收敛后清空）
    pub(crate) draft_last: Option<EventDraft>,
    /// Apple Calendar HIG 重复日程范围确认 Sheet 状态
    pub(crate) pending_recurring_action: Option<PendingRecurringAction>,
    pub(crate) pending_recurring_last: Option<PendingRecurringAction>,
    /// 独立重复例外日程卡片的右键上下文菜单
    pub(crate) event_context_menu: Option<EventContextMenu>,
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
    /// 月/年视图共用单日速览与溢出浮层状态：(目标日期, 触发锚点坐标, 打开时间戳)
    pub(crate) day_peek: Option<(NaiveDate, Point<Pixels>, Instant)>,
    /// 关闭单日速览后的退场快照（仅在 `day_peek_open_t > 0.03` 退场期间保留）
    pub(crate) day_peek_last: Option<(NaiveDate, Point<Pixels>, Instant)>,
    /// 右键日期格子/列头打开的轻量日期标记浮层（图标 + 单格深色）
    pub(crate) day_marker: Option<DayMarkerPopover>,
    pub(crate) day_marker_last: Option<DayMarkerPopover>,
    /// 小米天气未来 7 天缓存与城市搜索运行时状态
    pub(crate) weather: WeatherRuntime,
    pub(crate) weather_city_input: Entity<InputState>,
    /// 谷歌日历双向同步与 iCal 订阅配置及运行时状态
    pub(crate) google_cfg: GoogleCalendarConfig,
    pub(crate) google_sync: GoogleSyncRuntime,
    pub(crate) gcal_client_id_input: Entity<InputState>,
    pub(crate) gcal_client_secret_input: Entity<InputState>,
    pub(crate) ics_name_input: Entity<InputState>,
    pub(crate) ics_url_input: Entity<InputState>,
    /// 苹果 iCloud CalDAV 双向同步配置与运行时状态
    pub(crate) icloud_cfg: ICloudCalendarConfig,
    pub(crate) icloud_sync: ICloudSyncRuntime,
    /// 设置 → 同步页当前选中的云服务分段：0 = Google, 1 = Apple
    pub(crate) sync_provider_tab: u8,
    pub(crate) icloud_apple_id_input: Entity<InputState>,
    pub(crate) icloud_app_password_input: Entity<InputState>,
    /// 现代化本地与自托管备份配置及运行时状态
    pub(crate) backup_cfg: BackupConfig,
    pub(crate) backup_runtime: BackupRuntime,
    /// GitHub 自动更新与更新公告运行时状态
    pub(crate) updater: UpdateRuntime,
    pub(crate) backup_server_url_input: Entity<InputState>,
    pub(crate) backup_server_token_input: Entity<InputState>,
    /// 左侧迷你月历翻月方向微滑状态：`(start_px, started_at)`
    pub(crate) mini_month_slide: Option<(f32, Instant)>,
    /// 月视图滚轮翻月防抖时间戳与精密触控板像素累加器
    pub(crate) month_wheel_at: Option<Instant>,
    pub(crate) month_wheel_accum: f32,
    pub(crate) month_wheel_accum_at: Option<Instant>,
    /// 月视图单格深色模式开关过渡动画：`day -> (from_t, to_t, started_at)`（260ms 缓动，收敛自动清理零静止开销）
    pub(crate) month_dark_anims: HashMap<NaiveDate, (f32, f32, Instant)>,
    /// iCloud 连接代次（断开时递增以作废在途连接回调）
    pub(crate) icloud_connect_gen: u64,
    /// 最近推送回写的外部事件 ID 保护集合（避免在途旧拉取误删刚新建的日程）
    pub(crate) recent_pushed_ext_ids: HashSet<String>,
    /// 正在向 Google 发起初始 POST 创建的本地事件 ID 集合（防并发重复 POST）
    pub(crate) inflight_google_creates: HashMap<String, u64>,
    pub(crate) inflight_google_create_seq: u64,
    /// 年视图预聚合索引缓存（按 `(year, events_rev, focus_mask, hidden_mask)` O(1) 零拷贝命中）
    pub(crate) year_index_cache:
        RefCell<Option<((i32, u64, bool, u16), Rc<YearCalendarIndex>)>>,
    /// 过滤后可见日程切片缓存（按 `(events_rev, hidden_mask)` O(1) 命中，消除每帧全量克隆）
    pub(crate) visible_events_cache: RefCell<Option<((u64, u16), Rc<[CalendarEvent]>)>>,
    /// 事件 ID → `self.events` 下标哈希表缓存（按 `events_rev` O(1) 查找）
    pub(crate) event_idx_cache: RefCell<Option<(u64, HashMap<String, usize>)>>,
    /// 网格视图派生布局快照缓存（无拖拽/编辑草稿时 0 重算）
    pub(crate) grid_layout_cache:
        RefCell<Option<(GridLayoutCacheKey, Rc<GridLayoutSnapshot>)>>,
    /// 月视图 5–6 周派生布局快照缓存
    pub(crate) month_layout_cache:
        RefCell<Option<(MonthLayoutCacheKey, Rc<Vec<MonthWeekLayout>>)>>,
    /// 左侧迷你月历 42 天色点缓存
    pub(crate) sidebar_dots_cache:
        RefCell<Option<(SidebarDotsCacheKey, Rc<HashMap<NaiveDate, Vec<CalendarColor>>>)>>,
    pub(crate) drag: Option<DragSession>,
    /// 星期行左右拖移松手后的临界阻尼回弹偏移 `(initial_px, released_at)`（收敛后清零，静止 0% CPU）
    pub(crate) pan_settle: Option<(f32, Instant)>,
    /// 网格视图精密触控板横向 1:1 连续滑移像素偏移（停手 110ms 后自动交接给 `pan_settle` 吸合对齐）
    pub(crate) wheel_pan_px: f32,
    pub(crate) wheel_pan_gen: u64,
    pub(crate) grid_hwheel_at: Option<Instant>,
    /// 顶栏 `< | 今天 | >` 导航按钮触感微推回弹：`(btn_idx: 0=prev / 1=today / 2=next, started_at, boundary_bump)`
    pub(crate) nav_kick: Option<(u8, Instant, bool)>,
    /// 月/年/议程/屏幕时间方向性翻页平滑过渡：`(start_px, started_at)`（可中断叠加，临界阻尼零过冲）
    pub(crate) nav_slide: Option<(f32, Instant)>,
    /// 点击已排期待办定位时的卡片聚光灯焦点：`(event_id, day, started_at)`（短暂压暗虚化其余卡片，1.4s 自动收尾）
    pub(crate) focus_spotlight: Option<(String, NaiveDate, Instant)>,
    /// 网格垂直平滑滚动定位动画：`(from_y, to_y, started_at)`（用户手动滚轮或拖拽时立刻中断）
    pub(crate) grid_scroll_anim: Option<(f32, f32, Instant)>,
    /// 待办新入/退回归位高亮过渡：`(todo_id, started_at)`（520ms 轻柔上浮落位与柔和色环消散）
    pub(crate) todo_arrival: Option<(String, Instant)>,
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
    /// 日 ↔ 周 ↔ 月连续空间缩放变形状态与松手防抖代次（静止态零额外布局开销）
    pub(crate) spatial_morph: SpatialMorphState,
    pub(crate) morph_release_gen: u64,
    /// 最近一次拉伸时长卡片缓存（用于松手/缩成矮卡时右下角时长胶囊丝滑淡出退场）
    pub(crate) last_resize_pill: Option<(String, NaiveDate, u16)>,
    pub(crate) autoscroll_running: bool,
    pub(crate) status_hint: Option<SharedString>,
    pub(crate) status_hint_active: bool,
    pub(crate) screen_time: ScreenTimeRuntime,
    /// 当前帧液态玻璃光学色块缓存（仅 `UiTheme::Glass` 下采集，供悬浮抽屉与浮层弹窗 0 帧延迟透色）
    pub(crate) glass_blobs: RefCell<Vec<GlassColorBlob>>,
    pub(crate) now_mins: u16,
    pub(crate) today: NaiveDate,

    pub(crate) main_window_handle: AnyWindowHandle,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) grid_scroll: ScrollHandle,
    pub(crate) st_scroll: ScrollHandle,
    pub(crate) st_pending_scroll: bool,
    pub(crate) allday_bounds: BoundsTracker,
    pub(crate) grid_viewport_bounds: BoundsTracker,
    pub(crate) grid_content_bounds: BoundsTracker,
    pub(crate) month_grid_bounds: BoundsTracker,
    pub(crate) main_canvas_bounds: BoundsTracker,
    pub(crate) todo_drawer_bounds: BoundsTracker,
    pub(crate) span_btn_bounds: BoundsTracker,
    pub(crate) settings_btn_bounds: BoundsTracker,
    pub(crate) view_menu_btn_bounds: BoundsTracker,
    pub(crate) st_bucket_btn_bounds: BoundsTracker,
    pub(crate) zoom_slider: Entity<SliderState>,
    pub(crate) density_slider: Entity<SliderState>,
    pub(crate) day_end_slider: Entity<SliderState>,
    pub(crate) prep_slider: Entity<SliderState>,
    pub(crate) todo_input: Entity<InputState>,
    pub(crate) editing_todo_id: Option<String>,
    pub(crate) editing_todo_title_input: Entity<InputState>,
    pub(crate) editing_todo_notes_input: Entity<InputState>,
    pub(crate) todo_new_color: CalendarColor,
    pub(crate) draft_title_input: Entity<InputState>,
    pub(crate) draft_notes_input: Entity<InputState>,
    pub(crate) nl_input: Entity<InputState>,
    pub(crate) nl_mode: NlMode,
    pub(crate) nl_opened_at: Option<Instant>,
    pub(crate) nl_nudge_at: Option<Instant>,
    pub(crate) nl_flash_at: Option<Instant>,
    pub(crate) nl_flash_kind: Option<NlTokenKind>,
    pub(crate) nl_day_soft_override: Option<bool>,
    pub(crate) nl_time_soft_override: Option<bool>,
    pub(crate) nl_duration_override: Option<u16>,
    pub(crate) nl_prep_override: Option<Option<u16>>,
    pub(crate) nl_followup_override: Option<Option<u16>>,
    pub(crate) nl_color_override: Option<CalendarColor>,
    pub(crate) nl_target_override: Option<NlTargetKind>,
    pub(crate) nl_all_day_override: Option<bool>,
    pub(crate) nl_priority_override: Option<u8>,
    pub(crate) nl_recurrence_override: Option<Recurrence>,
    pub(crate) nl_recurrence_rule_override: Option<Option<RecurrenceRule>>,
    pub(crate) nl_due_date_override: Option<Option<NaiveDate>>,
    pub(crate) nl_skip_schedule_override: bool,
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
        let mut prefs = store.load_prefs();
        let google_cfg = store.load_google_config();
        let icloud_cfg = store.load_icloud_config();
        let backup_cfg = store.load_backup_config();
        if !prefs.screen_time_enabled {
            if prefs.view_mode == ViewMode::ScreenTime {
                prefs.view_mode = ViewMode::Grid;
            }
            prefs.grid_compare_screen_time = false;
        }

        apply_window_surface(prefs.dark_mode, prefs.ui_theme, window, cx);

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
        let density_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_HOUR_HEIGHT)
                .max(MAX_HOUR_HEIGHT)
                .step(2.0)
                .default_value(prefs.hour_height)
        });
        let day_end_slider = cx.new(|_| {
            SliderState::new()
                .min(24.0)
                .max(day0_core::model::MAX_DAY_END_HOUR as f32)
                .step(1.0)
                .default_value(prefs.clamped_day_end_hour() as f32)
        });
        let prep_slider = cx.new(|_| {
            SliderState::new()
                .min(5.0)
                .max(MAX_PREP_MINS as f32)
                .step(5.0)
                .default_value(30.0)
        });

        let init_txt = UiText::of(prefs.lang);
        let todo_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.todo_placeholder));
        let editing_todo_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.title_placeholder));
        let editing_todo_notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.notes_placeholder));
        let draft_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.title_placeholder));
        let draft_notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.notes_placeholder));
        let nl_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(init_txt.nl_pill_placeholder));
        let weather_city_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(init_txt.pref_weather_city_placeholder)
        });
        let gcal_client_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.sync_client_id)
                .default_value(google_cfg.client_id.clone())
        });
        let gcal_client_secret_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.sync_client_secret)
                .default_value(google_cfg.client_secret.clone())
        });
        let ics_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(init_txt.sync_ics_name_placeholder)
        });
        let ics_url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(init_txt.sync_ics_url_placeholder)
        });
        let icloud_apple_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.sync_apple_id)
                .default_value(icloud_cfg.apple_id.clone())
        });
        let icloud_app_password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.sync_app_password)
                .default_value(icloud_cfg.app_password.clone())
        });
        let backup_server_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.backup_server_url_placeholder)
                .default_value(backup_cfg.server_url.clone())
        });
        let backup_server_token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(init_txt.backup_server_token_placeholder)
                .default_value(backup_cfg.server_token.clone())
        });

        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe(&zoom_slider, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(val) = event;
            let next_h = val.start().clamp(MIN_HOUR_HEIGHT, MAX_HOUR_HEIGHT);
            if (this.prefs.hour_height - next_h).abs() > 0.1 {
                this.zoom_anchor_y = None;
                this.prefs.hour_height = next_h;
                this.density_slider
                    .update(cx, |s, cx| s.sync_value(next_h, cx));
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
        }));

        subscriptions.push(cx.subscribe(&density_slider, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(val) = event;
            let next_h = val.start().clamp(MIN_HOUR_HEIGHT, MAX_HOUR_HEIGHT);
            if (this.prefs.hour_height - next_h).abs() > 0.1 {
                this.zoom_anchor_y = None;
                this.prefs.hour_height = next_h;
                this.zoom_slider
                    .update(cx, |s, cx| s.sync_value(next_h, cx));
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
        }));

        subscriptions.push(cx.subscribe(&day_end_slider, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(val) = event;
            let end_h = val
                .start()
                .round()
                .clamp(24.0, day0_core::model::MAX_DAY_END_HOUR as f32) as u8;
            this.set_day_end_hour(end_h, cx);
        }));

        subscriptions.push(cx.subscribe(&prep_slider, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(val) = event;
            let mins = val.start().round().clamp(5.0, MAX_PREP_MINS as f32) as u16;
            if let Some(d) = &mut this.draft {
                if d.prep_mins != mins || !d.prep_kind.is_active() {
                    d.prep_mins = mins;
                    if !d.prep_kind.is_active() {
                        d.prep_kind = PrepKind::Prep;
                    }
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
            &editing_todo_title_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_edit_todo(window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &editing_todo_notes_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_edit_todo(window, cx);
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
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.nl_day_soft_override = None;
                    this.nl_time_soft_override = None;
                    this.nl_duration_override = None;
                    this.nl_prep_override = None;
                    this.nl_followup_override = None;
                    this.nl_all_day_override = None;
                    this.nl_priority_override = None;
                    this.nl_recurrence_override = None;
                    this.nl_recurrence_rule_override = None;
                    this.nl_due_date_override = None;
                    this.nl_skip_schedule_override = false;
                    this.nl_debounce_gen = this.nl_debounce_gen.wrapping_add(1);
                    let req_gen = this.nl_debounce_gen;
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(StdDuration::from_millis(55))
                            .await;
                        let _ = weak.update(cx, |this, cx| {
                            if this.nl_debounce_gen == req_gen && this.nl_mode == NlMode::Composing
                            {
                                this.refresh_nl_solver(cx);
                            }
                        });
                    })
                    .detach();
                }
                InputEvent::PressEnter { .. } => {
                    this.nl_debounce_gen = this.nl_debounce_gen.wrapping_add(1);
                    this.refresh_nl_solver(cx);
                    this.submit_nl_composer(window, cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &weather_city_input,
            window,
            |this, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    let q = state.read(cx).value().trim().to_string();
                    this.schedule_weather_city_search(q, cx);
                }
                InputEvent::PressEnter { .. } => {
                    let q = state.read(cx).value().trim().to_string();
                    this.run_weather_city_search_now(q, cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &ics_url_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.add_ics_feed(window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &icloud_app_password_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.connect_icloud(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &backup_server_url_input,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Blur) {
                    this.sync_backup_server_inputs(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &backup_server_token_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.run_backup_now(window, cx);
                }
                InputEvent::Blur => {
                    this.sync_backup_server_inputs(cx);
                }
                _ => {}
            },
        ));

        let grid_scroll = ScrollHandle::new();
        grid_scroll.set_offset(point(px(0.0), px(-(prefs.hour_height * 6.1))));
        let st_scroll = ScrollHandle::new();

        // 每 30 秒后台刷新一次当前红线时刻，并在 ClipFlow 后续启动或迁移目录时自动重连
        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(StdDuration::from_secs(30))
                    .await;
                let alive = weak
                    .update_in(cx, |this, window, cx| {
                        let now = Local::now();
                        let next_today = now.date_naive();
                        let next_mins = (now.hour() * 60 + now.minute()) as u16;
                        let changed = next_today != this.today || next_mins != this.now_mins;
                        this.today = next_today;
                        this.now_mins = next_mins;
                        if this.prefs.screen_time_enabled
                            && (this.prefs.view_mode == ViewMode::ScreenTime
                                || this.prefs.grid_compare_screen_time)
                        {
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
                        }
                        if this.prefs.weather_enabled
                            && this
                                .weather
                                .needs_refresh(&this.prefs.weather_location_key)
                        {
                            this.refresh_weather_forecast(cx);
                        }
                        if this.google_sync.needs_auto_sync(&this.google_cfg) {
                            this.sync_google_now(cx);
                        }
                        if this.icloud_sync.needs_auto_sync(&this.icloud_cfg) {
                            this.sync_icloud_now(cx);
                        }
                        this.maybe_run_auto_backup(window, cx);
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        if prefs.weather_enabled {
            cx.spawn(async move |weak, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.refresh_weather_forecast(cx);
                });
            })
            .detach();
        }
        if google_cfg.has_any_sync_source() {
            cx.spawn(async move |weak, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.sync_google_now(cx);
                });
            })
            .detach();
        }
        if icloud_cfg.has_enabled_calendars() {
            cx.spawn(async move |weak, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.sync_icloud_now(cx);
                });
            })
            .detach();
        }
        let init_sync_tab = if icloud_cfg.is_connected() && !google_cfg.is_oauth_connected() {
            1
        } else {
            0
        };

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let init_nl_spec = parse_nl_schedule("", today, prefs.lang);

        let init_hour_h = prefs.hour_height;
        let show_onboarding = !prefs.has_completed_onboarding;
        let onboard_now = show_onboarding.then(Instant::now);
        let onboarding_preview_anim =
            crate::ui::onboarding::OnboardingPreviewAnim::from_prefs(&prefs);
        let mut screen_time = if prefs.screen_time_enabled {
            ScreenTimeRuntime::new_lazy(prefs.clipflow_data_dir.clone(), prefs.lang)
        } else {
            ScreenTimeRuntime::disabled()
        };
        let st_wake = Arc::new(WakeSignal::new());
        let st_wake_cb = Arc::clone(&st_wake);
        screen_time.set_wake_callback(Arc::new(move || st_wake_cb.notify()));
        cx.spawn(async move |weak, cx| {
            loop {
                st_wake.wait().await;
                let alive = weak
                    .update(cx, |this, cx| {
                        if this.screen_time.drain_replies() {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        let mut backup_runtime = BackupRuntime::default();
        backup_runtime.last_fingerprint = compute_data_fingerprint(&events, &todos);
        let show_whats_new_on_boot = !show_onboarding
            && prefs.last_seen_announcement_version != CURRENT_VERSION;
        let auto_check_on_boot = prefs.auto_check_updates && !show_onboarding;
        let mut updater = UpdateRuntime::default();
        if show_whats_new_on_boot {
            updater.modal_mode = UpdateModalMode::WhatsNew;
            updater.modal_open = true;
        }
        if auto_check_on_boot {
            cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(StdDuration::from_millis(3500))
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    if this.prefs.auto_check_updates && !this.onboarding_open {
                        this.check_for_updates(false, cx);
                    }
                });
            })
            .detach();
        }
        let init_backups_dir = resolve_backups_dir_for_db(store.db_path(), &backup_cfg.local_dir);
        cx.spawn(async move |weak, cx| {
            let snapshots = cx
                .background_executor()
                .spawn(async move { list_local_backup_snapshots(&init_backups_dir) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.backup_runtime.local_snapshots = snapshots;
                if this.prefs_window_open && this.prefs_tab == SettingsTab::Data {
                    cx.notify();
                }
            });
        })
        .detach();
        // 启动 1.2s 后静默检查云端同步新鲜度（解耦于本地 1h/24h 自动备份间隔）
        cx.spawn_in(window, async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(1200))
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.check_server_sync_freshness(false, window, cx);
            });
        })
        .detach();
        // 窗口重新获得焦点时轻量检查云端新鲜度（内置 15s 冷却）
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.check_server_sync_freshness(false, window, cx);
            }
        }));
        let main_window_handle = window.window_handle();
        Self {
            store,
            events,
            todos,
            events_rev: 1,
            todos_rev: 1,
            last_backup_data_rev: 2,
            nl_debounce_gen: 0,
            month_drag_slot_cache: None,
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
            view_menu_open: false,
            view_menu_sub: None,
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
            draft_last: None,
            pending_recurring_action: None,
            pending_recurring_last: None,
            event_context_menu: None,
            popover_opened_at: None,
            popover_nudge_at: None,
            popover_time_picker: 0,
            popover_icon_picker: false,
            ruler_drag: None,
            ruler_expanded: false,
            agenda_peek: None,
            agenda_peek_changed_at: None,
            agenda_show_ended: false,
            day_peek: None,
            day_peek_last: None,
            day_marker: None,
            day_marker_last: None,
            weather: WeatherRuntime::default(),
            weather_city_input,
            google_cfg,
            google_sync: GoogleSyncRuntime::default(),
            gcal_client_id_input,
            gcal_client_secret_input,
            ics_name_input,
            ics_url_input,
            icloud_cfg,
            icloud_sync: ICloudSyncRuntime::default(),
            sync_provider_tab: init_sync_tab,
            icloud_apple_id_input,
            icloud_app_password_input,
            backup_cfg,
            backup_runtime,
            updater,
            backup_server_url_input,
            backup_server_token_input,
            mini_month_slide: None,
            month_wheel_at: None,
            month_wheel_accum: 0.0,
            month_wheel_accum_at: None,
            month_dark_anims: HashMap::new(),
            icloud_connect_gen: 0,
            recent_pushed_ext_ids: HashSet::new(),
            inflight_google_creates: HashMap::new(),
            inflight_google_create_seq: 0,
            year_index_cache: RefCell::new(None),
            visible_events_cache: RefCell::new(None),
            event_idx_cache: RefCell::new(None),
            grid_layout_cache: RefCell::new(None),
            month_layout_cache: RefCell::new(None),
            sidebar_dots_cache: RefCell::new(None),
            drag: None,
            pan_settle: None,
            wheel_pan_px: 0.0,
            wheel_pan_gen: 0,
            grid_hwheel_at: None,
            nav_kick: None,
            nav_slide: None,
            focus_spotlight: None,
            grid_scroll_anim: None,
            todo_arrival: None,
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
            spatial_morph: SpatialMorphState::new(today),
            morph_release_gen: 0,
            last_resize_pill: None,
            autoscroll_running: false,
            status_hint: None,
            status_hint_active: false,
            screen_time,
            glass_blobs: RefCell::new(Vec::new()),
            now_mins,
            today,
            main_window_handle,
            focus_handle,
            grid_scroll,
            st_scroll,
            st_pending_scroll: true,
            allday_bounds: BoundsTracker::default(),
            grid_viewport_bounds: BoundsTracker::default(),
            grid_content_bounds: BoundsTracker::default(),
            month_grid_bounds: BoundsTracker::default(),
            main_canvas_bounds: BoundsTracker::default(),
            todo_drawer_bounds: BoundsTracker::default(),
            span_btn_bounds: BoundsTracker::default(),
            settings_btn_bounds: BoundsTracker::default(),
            view_menu_btn_bounds: BoundsTracker::default(),
            st_bucket_btn_bounds: BoundsTracker::default(),
            zoom_slider,
            density_slider,
            day_end_slider,
            prep_slider,
            todo_input,
            editing_todo_id: None,
            editing_todo_title_input,
            editing_todo_notes_input,
            todo_new_color: CalendarColor::Amber,
            draft_title_input,
            draft_notes_input,
            nl_input,
            nl_mode: NlMode::Idle,
            nl_opened_at: None,
            nl_nudge_at: None,
            nl_flash_at: None,
            nl_flash_kind: None,
            nl_day_soft_override: None,
            nl_time_soft_override: None,
            nl_duration_override: None,
            nl_prep_override: None,
            nl_followup_override: None,
            nl_color_override: None,
            nl_target_override: None,
            nl_all_day_override: None,
            nl_priority_override: None,
            nl_recurrence_override: None,
            nl_recurrence_rule_override: None,
            nl_due_date_override: None,
            nl_skip_schedule_override: false,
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

    #[inline]
    pub(crate) fn bump_events_rev(&mut self) {
        self.events_rev = self.events_rev.wrapping_add(1);
        self.month_drag_slot_cache = None;
    }

    #[inline]
    pub(crate) fn bump_todos_rev(&mut self) {
        self.todos_rev = self.todos_rev.wrapping_add(1);
    }

    #[inline]
    pub(crate) fn data_rev(&self) -> u64 {
        self.events_rev.wrapping_add(self.todos_rev)
    }

    pub(crate) fn visible_events_rc(&self) -> Rc<[CalendarEvent]> {
        let key = (self.events_rev, self.hidden_colors_bitmask());
        if let Some((cached_key, slice)) = self.visible_events_cache.borrow().as_ref() {
            if *cached_key == key {
                return Rc::clone(slice);
            }
        }
        let filtered: Rc<[CalendarEvent]> = if self.hidden_colors.is_empty() {
            Rc::from(self.events.as_slice())
        } else {
            self.events
                .iter()
                .filter(|ev| !self.hidden_colors.contains(&ev.color))
                .cloned()
                .collect::<Vec<_>>()
                .into()
        };
        *self.visible_events_cache.borrow_mut() = Some((key, Rc::clone(&filtered)));
        filtered
    }

    pub(crate) fn visible_events(&self) -> Vec<CalendarEvent> {
        self.visible_events_rc().to_vec()
    }

    pub(crate) fn find_event_index_by_id(&self, id: &str) -> Option<usize> {
        let rev = self.events_rev;
        let needs_build = self
            .event_idx_cache
            .borrow()
            .as_ref()
            .is_none_or(|(r, _)| *r != rev);
        if needs_build {
            let mut map = HashMap::with_capacity(self.events.len());
            for (idx, ev) in self.events.iter().enumerate() {
                map.insert(ev.id.clone(), idx);
            }
            *self.event_idx_cache.borrow_mut() = Some((rev, map));
        }
        self.event_idx_cache
            .borrow()
            .as_ref()
            .and_then(|(_, map)| map.get(id).copied())
    }

    pub(crate) fn find_event_by_id(&self, id: &str) -> Option<&CalendarEvent> {
        self.find_event_index_by_id(id)
            .and_then(|idx| self.events.get(idx))
    }

    pub(crate) fn hidden_colors_bitmask(&self) -> u16 {
        let mut mask = 0u16;
        for (i, c) in CalendarColor::ALL.iter().enumerate() {
            if self.hidden_colors.contains(c) {
                mask |= 1 << i;
            }
        }
        mask
    }

    pub(crate) fn cached_year_index(&self, year: i32) -> Rc<YearCalendarIndex> {
        let key = (
            year,
            self.events_rev,
            self.prefs.focus_mask,
            self.hidden_colors_bitmask(),
        );
        if let Some((cached_key, idx)) = self.year_index_cache.borrow().as_ref() {
            if *cached_key == key {
                return Rc::clone(idx);
            }
        }
        let visible = self.visible_events_rc();
        let idx = Rc::new(build_year_index(year, &visible, self.prefs.focus_mask));
        *self.year_index_cache.borrow_mut() = Some((key, Rc::clone(&idx)));
        idx
    }

    pub(crate) fn open_day_peek(
        &mut self,
        day: NaiveDate,
        anchor: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.selected_date = day;
        self.day_peek = Some((day, anchor, Instant::now()));
        cx.notify();
    }

    pub(crate) fn close_day_peek(&mut self, cx: &mut Context<Self>) {
        if self.day_peek.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn drill_to_day_grid(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        let prev_mode = self.prefs.view_mode;
        let prev_anchor = self.anchor_date;
        self.day_peek = None;
        self.span_menu_open = false;
        self.view_menu_sub = None;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        self.wheel_pan_px = 0.0;
        self.pan_settle = None;
        self.selected_date = day;
        self.mini_month = NaiveDate::from_ymd_opt(day.year(), day.month(), 1).unwrap_or(day);
        self.prefs.view_mode = ViewMode::Grid;
        self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
        if prev_mode == ViewMode::Month {
            let days_count = self.prefs.days_count.clamp(1, 14);
            let (month_year, month_num) = if self.spatial_morph.active {
                (self.spatial_morph.month_year, self.spatial_morph.month_num)
            } else {
                (prev_anchor.year(), prev_anchor.month())
            };
            let grid_anchor = compute_grid_anchor_for_focal(day, days_count);
            self.anchor_date = grid_anchor;
            self.view_mode_changed_at = None;
            self.spatial_morph.start_discrete(
                false,
                day,
                month_year,
                month_num,
                grid_anchor,
                days_count,
                Instant::now(),
            );
        } else {
            self.anchor_date = day;
            self.spatial_morph.cancel();
            self.view_mode_changed_at = Some(Instant::now());
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn drill_to_month_view(
        &mut self,
        first_of_month: NaiveDate,
        cx: &mut Context<Self>,
    ) {
        self.day_peek = None;
        self.span_menu_open = false;
        self.view_menu_sub = None;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        self.wheel_pan_px = 0.0;
        self.pan_settle = None;
        self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
        self.spatial_morph.cancel();
        self.anchor_date = first_of_month;
        self.selected_date = first_of_month;
        self.mini_month = first_of_month;
        self.prefs.view_mode = ViewMode::Month;
        self.view_mode_changed_at = Some(Instant::now());
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn start_month_event_drag(
        &mut self,
        event: CalendarEvent,
        origin_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.day_peek = None;
        self.span_menu_open = false;
        self.view_menu_sub = None;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        self.wheel_pan_px = 0.0;
        self.pan_settle = None;
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::MoveMonthEvent {
                    event,
                    origin_date,
                    target_date: Some(origin_date),
                    hover_todo_drawer: false,
                },
            ),
            cx,
        );
    }

    pub(crate) fn step_mini_month(&mut self, delta_months: i32, cx: &mut Context<Self>) {
        self.mini_month = shift_months(self.mini_month, delta_months);
        let cur = self
            .mini_month_slide
            .map(|(x0, at)| {
                let t = at.elapsed().as_secs_f32().max(0.0);
                let x = x0 * (1.0 + 22.0 * t) * (-22.0 * t).exp();
                if x.abs() < 0.25 || t > 0.35 { 0.0 } else { x }
            })
            .unwrap_or(0.0);
        let dir = delta_months.signum() as f32;
        self.mini_month_slide = Some(((cur + dir * 18.0).clamp(-32.0, 32.0), Instant::now()));
        cx.notify();
    }

    /// 评估当前帧已排期待办定位的「聚光灯」动效：返回 `Option<(event_id, day, spot_t, lift_y)>`。
    /// - `spot_t` (0..1)：其余卡片淡隐虚化强度 + 目标卡片柔和亮框投影强度
    /// - `lift_y` (-3.5..0)：目标卡片轻盈上浮微回弹像素
    pub(crate) fn evaluate_spotlight(
        &mut self,
        reduce: bool,
        window: &mut Window,
    ) -> Option<(String, NaiveDate, f32, f32)> {
        let (ev_id, day, at) = self.focus_spotlight.clone()?;
        let t = at.elapsed().as_secs_f32().max(0.0);
        if reduce {
            if t > 0.90 {
                self.focus_spotlight = None;
                return None;
            }
            // 减弱动效模式下不空刷 120fps，由跳转时的单次 920ms 定时器自动清除
            return Some((ev_id, day, 1.0, 0.0));
        }
        const TOTAL_SECS: f32 = 1.45;
        if t >= TOTAL_SECS {
            self.focus_spotlight = None;
            return None;
        }
        window.request_animation_frame();
        // 0..0.18s 柔入，0.18..0.95s 稳态聚焦，0.95..1.45s 柔和消散
        let spot_t = if t < 0.18 {
            smoothstep(0.0, 0.18, t)
        } else if t < 0.95 {
            1.0
        } else {
            1.0 - smoothstep(0.95, TOTAL_SECS, t)
        };
        // 前 0.42s 轻盈上浮 -3.5px 后临界阻尼轻落归位
        let lift_y = if t < 0.14 {
            -3.5 * smoothstep(0.0, 0.14, t)
        } else if t < 0.56 {
            let dt = t - 0.14;
            -3.5 * (1.0 + 13.0 * dt) * (-13.0 * dt).exp()
        } else {
            0.0
        };
        Some((ev_id, day, spot_t, lift_y))
    }

    /// 步进网格垂直平滑定位滚动（临界阻尼缓停，收敛后自动清零停帧）。
    pub(crate) fn step_grid_scroll_anim(&mut self, reduce: bool, window: &mut Window) {
        let Some((from_y, to_y, at)) = self.grid_scroll_anim else {
            return;
        };
        if reduce {
            self.grid_scroll.set_offset(point(px(0.0), px(-to_y)));
            self.grid_scroll_anim = None;
            return;
        }
        let t = at.elapsed().as_secs_f32().max(0.0);
        const DUR: f32 = 0.34;
        if t >= DUR {
            self.grid_scroll.set_offset(point(px(0.0), px(-to_y)));
            self.grid_scroll_anim = None;
            return;
        }
        let u = (t / DUR).clamp(0.0, 1.0);
        // Apple 风格立方缓出（快起柔停、零回弹）
        let p = 1.0 - (1.0 - u).powi(3);
        let cur_y = from_y + (to_y - from_y) * p;
        self.grid_scroll.set_offset(point(px(0.0), px(-cur_y)));
        window.request_animation_frame();
    }

    /// 评估待办卡片刚归位/新入时的轻柔入场过渡：`Option<(todo_id, offset_y, highlight_alpha)>`。
    pub(crate) fn evaluate_todo_arrival(
        &mut self,
        reduce: bool,
        window: &mut Window,
    ) -> Option<(String, f32, f32)> {
        let (tid, at) = self.todo_arrival.clone()?;
        let t = at.elapsed().as_secs_f32().max(0.0);
        if reduce || t >= 0.56 {
            self.todo_arrival = None;
            return None;
        }
        window.request_animation_frame();
        let p = 1.0 - (1.0 - (t / 0.28).clamp(0.0, 1.0)).powi(3);
        let offset_y = (1.0 - p) * 7.0;
        let highlight = (1.0 - smoothstep(0.12, 0.56, t)).clamp(0.0, 1.0);
        Some((tid, offset_y, highlight))
    }

    pub(crate) fn evaluate_mini_month_slide(
        &mut self,
        reduce: bool,
        window: &mut Window,
    ) -> (f32, f32) {
        let Some((x0, at)) = self.mini_month_slide else {
            return (0.0, 1.0);
        };
        if reduce {
            self.mini_month_slide = None;
            return (0.0, 1.0);
        }
        let t = at.elapsed().as_secs_f32().max(0.0);
        const OMEGA: f32 = 22.0;
        let x = x0 * (1.0 + OMEGA * t) * (-OMEGA * t).exp();
        let op = (0.68 + 0.32 * smoothstep(0.0, 0.11, t)).clamp(0.68, 1.0);
        if (x.abs() < 0.25 && t > 0.12) || t > 0.35 {
            self.mini_month_slide = None;
            return (0.0, 1.0);
        }
        window.request_animation_frame();
        (x, op)
    }

    pub(crate) fn handle_month_wheel_scroll(
        &mut self,
        ev: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.onboarding_open
            || self.updater.modal_open
            || self.is_conflict_sheet_open()
            || self.prefs_window_open
            || self.view_menu_open
            || self.pending_recurring_action.is_some()
            || self.event_context_menu.is_some()
            || self.draft.is_some()
            || self.day_peek.is_some()
            || self.day_marker.is_some()
            || self.nl_mode == NlMode::Composing
            || self.drag.is_some()
        {
            return;
        }
        if ev.modifiers.control || ev.modifiers.platform || ev.modifiers.alt {
            self.handle_calendar_scroll(ev, window, cx);
            return;
        }
        let (dx, dy, is_pixels) = match ev.delta {
            ScrollDelta::Lines(p) => (p.x, p.y, false),
            ScrollDelta::Pixels(p) => (f32::from(p.x) / 48.0, f32::from(p.y) / 48.0, true),
        };
        let delta = match self.prefs.month_scroll_direction {
            MonthScrollDirection::Vertical => dy,
            MonthScrollDirection::Horizontal => {
                if dx.abs() > dy.abs() * 1.15 && dx.abs() > 0.01 {
                    dx
                } else {
                    dy
                }
            }
        };
        if delta.abs() < 0.004 {
            return;
        }
        let now = Instant::now();
        if self
            .month_wheel_at
            .is_some_and(|prev| now.duration_since(prev).as_millis() < 260)
        {
            self.month_wheel_accum = 0.0;
            return;
        }
        let trigger_dir = if is_pixels {
            if self
                .month_wheel_accum_at
                .is_some_and(|prev| now.duration_since(prev).as_millis() > 220)
            {
                self.month_wheel_accum = 0.0;
            }
            self.month_wheel_accum_at = Some(now);
            self.month_wheel_accum += delta;
            if self.month_wheel_accum.abs() >= 0.85 {
                let d = self.month_wheel_accum;
                self.month_wheel_accum = 0.0;
                Some(d)
            } else {
                None
            }
        } else if delta.abs() >= 0.35 {
            self.month_wheel_accum = 0.0;
            Some(delta)
        } else {
            None
        };
        let Some(fire_delta) = trigger_dir else {
            return;
        };
        self.month_wheel_at = Some(now);
        cx.stop_propagation();
        if fire_delta < 0.0 {
            self.shift_window(1, cx);
        } else {
            self.shift_window(-1, cx);
        }
    }

    pub(crate) fn flash_hint(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text: SharedString = msg.into();
        self.status_hint = Some(text.clone());
        self.status_hint_active = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(2200))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.status_hint.as_ref() == Some(&text) {
                    this.status_hint_active = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_settings_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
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
        self.density_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.day_end_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.prefs_drag = None;
        self.sync_backup_server_inputs(cx);
        if self.prefs_window_open {
            self.prefs_window_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn select_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        if self.prefs_tab != tab {
            self.density_slider.update(cx, |s, cx| s.cancel_drag(cx));
            self.day_end_slider.update(cx, |s, cx| s.cancel_drag(cx));
            if self.prefs_tab == SettingsTab::Data {
                self.sync_backup_server_inputs(cx);
            }
            self.prefs_tab = tab;
            self.prefs_tab_at = Some(Instant::now());
            if tab == SettingsTab::Data {
                let bdir = self.active_backups_dir();
                self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
            }
            cx.notify();
        }
    }

    pub(crate) fn on_prefs_drag_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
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
        let vp = window.viewport_size();
        let win_w = f32::from(vp.width).max(600.0);
        let win_h = f32::from(vp.height).max(460.0);
        let shell_w = 592.0_f32.min((win_w - 24.0).max(460.0));
        let base_left = ((win_w - shell_w) * 0.5).max(12.0);
        let max_x = (win_w - shell_w - 12.0 - base_left).max(0.0);
        let min_x = (12.0 - base_left).min(0.0);
        let max_body_h = (win_h - 172.0).clamp(240.0, 520.0);
        let est_h = (max_body_h + 102.0).min(win_h - 58.0);
        let max_top = (win_h - est_h - 16.0).max(42.0);
        let base_top = (win_h * 0.16).clamp(42.0, max_top);
        let min_y = (42.0 - base_top).min(0.0);
        let max_y = (max_top - base_top).max(0.0);

        let raw_x = f32::from(origin_off.x + (ev.position.x - origin_mouse.x)).clamp(min_x, max_x);
        let raw_y = f32::from(origin_off.y + (ev.position.y - origin_mouse.y)).clamp(min_y, max_y);
        self.prefs_offset = point(px(raw_x), px(raw_y));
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
            self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
            self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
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

    pub(crate) fn is_glass(&self) -> bool {
        self.prefs.ui_theme == UiTheme::Glass
    }

    pub(crate) fn apply_surface_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        apply_window_surface(self.prefs.dark_mode, self.prefs.ui_theme, window, cx);
    }

    pub(crate) fn set_ui_theme(
        &mut self,
        theme: UiTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.ui_theme == theme {
            return;
        }
        self.prefs.ui_theme = theme;
        self.store.save_prefs(&self.prefs);
        self.apply_surface_theme(window, cx);
        cx.notify();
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
        self.apply_surface_theme(window, cx);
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
        self.density_slider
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
            self.weather_city_input.update(cx, |s, cx| {
                s.set_placeholder(txt.pref_weather_city_placeholder, window, cx)
            });
            self.ics_name_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_ics_name_placeholder, window, cx)
            });
            self.ics_url_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_ics_url_placeholder, window, cx)
            });
            self.icloud_apple_id_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_apple_id, window, cx)
            });
            self.icloud_app_password_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_app_password, window, cx)
            });
            self.backup_server_url_input.update(cx, |s, cx| {
                s.set_placeholder(txt.backup_server_url_placeholder, window, cx)
            });
            self.backup_server_token_input.update(cx, |s, cx| {
                s.set_placeholder(txt.backup_server_token_placeholder, window, cx)
            });
            if self.nl_mode != NlMode::Idle {
                self.refresh_nl_solver(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn open_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let db = self.store.db_path().to_path_buf();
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
        if mode == ViewMode::ScreenTime && !self.prefs.screen_time_enabled {
            return;
        }
        let prev_mode = self.prefs.view_mode;
        if prev_mode == mode {
            if self.spatial_morph.active && matches!(mode, ViewMode::Grid | ViewMode::Month) {
                let to_month = mode == ViewMode::Month;
                let focal = self.spatial_morph.focal_date;
                let my = self.spatial_morph.month_year;
                let mn = self.spatial_morph.month_num;
                let ga = self.spatial_morph.grid_anchor;
                let dc = self.spatial_morph.grid_days_count;
                self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
                self.spatial_morph
                    .start_discrete(to_month, focal, my, mn, ga, dc, Instant::now());
                cx.notify();
            }
            return;
        }
        self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
        let prev_anchor = self.anchor_date;
        self.prefs.view_mode = mode;
        if prev_mode == ViewMode::Year {
            self.year_index_cache.borrow_mut().take();
        }
        if prev_mode == ViewMode::ScreenTime && !self.prefs.grid_compare_screen_time {
            self.screen_time.evict_inactive_caches();
            self.store.shrink_memory();
            crate::trim_process_memory();
        }
        if mode != ViewMode::Grid {
            self.nl_mode = NlMode::Idle;
        }
        self.span_menu_open = false;
        self.view_menu_sub = None;
        self.day_peek = None;
        self.nav_slide = None;
        self.pan_settle = None;
        self.wheel_pan_px = 0.0;
        self.numeric_rolls.reset("header-title");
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

        if prev_mode == ViewMode::Grid && mode == ViewMode::Month {
            let days_count = self.prefs.days_count.clamp(1, 14);
            let focal = if self.spatial_morph.active {
                self.spatial_morph.focal_date
            } else {
                self.grid_focal_date_default()
            };
            let (month_year, month_num) = if self.spatial_morph.active {
                (self.spatial_morph.month_year, self.spatial_morph.month_num)
            } else {
                (focal.year(), focal.month())
            };
            let grid_anchor = if self.spatial_morph.active {
                self.spatial_morph.grid_anchor
            } else {
                prev_anchor
            };
            self.selected_date = focal;
            self.anchor_date = if focal.year() == month_year && focal.month() == month_num {
                focal
            } else {
                NaiveDate::from_ymd_opt(month_year, month_num, 1).unwrap_or(focal)
            };
            self.mini_month =
                NaiveDate::from_ymd_opt(month_year, month_num, 1).unwrap_or(self.anchor_date);
            self.view_mode_changed_at = None;
            self.spatial_morph.start_discrete(
                true,
                focal,
                month_year,
                month_num,
                grid_anchor,
                days_count,
                Instant::now(),
            );
        } else if prev_mode == ViewMode::Month && mode == ViewMode::Grid {
            let days_count = self.prefs.days_count.clamp(1, 14);
            let focal = if self.spatial_morph.active {
                self.spatial_morph.focal_date
            } else {
                self.month_focal_date_default()
            };
            let (month_year, month_num) = if self.spatial_morph.active {
                (self.spatial_morph.month_year, self.spatial_morph.month_num)
            } else {
                (prev_anchor.year(), prev_anchor.month())
            };
            let grid_anchor = if self.spatial_morph.active {
                self.spatial_morph.grid_anchor
            } else {
                compute_grid_anchor_for_focal(focal, days_count)
            };
            self.selected_date = focal;
            self.anchor_date = grid_anchor;
            self.mini_month =
                NaiveDate::from_ymd_opt(focal.year(), focal.month(), 1).unwrap_or(focal);
            self.view_mode_changed_at = None;
            self.spatial_morph.start_discrete(
                false,
                focal,
                month_year,
                month_num,
                grid_anchor,
                days_count,
                Instant::now(),
            );
        } else {
            self.spatial_morph.cancel();
            self.view_mode_changed_at = Some(Instant::now());
        }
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
        let prev_mode = self.prefs.view_mode;
        let prev_anchor = self.anchor_date;
        let was_month = prev_mode == ViewMode::Month;
        let was_year = prev_mode == ViewMode::Year;
        let changed = self.prefs.days_count != clamped || was_month || was_year;
        self.prefs.days_count = clamped;
        if was_month {
            let focal = if self.spatial_morph.active {
                self.spatial_morph.focal_date
            } else {
                self.month_focal_date_default()
            };
            let (month_year, month_num) = if self.spatial_morph.active {
                (self.spatial_morph.month_year, self.spatial_morph.month_num)
            } else {
                (prev_anchor.year(), prev_anchor.month())
            };
            let grid_anchor = compute_grid_anchor_for_focal(focal, clamped);
            self.prefs.view_mode = ViewMode::Grid;
            self.selected_date = focal;
            self.anchor_date = grid_anchor;
            self.mini_month =
                NaiveDate::from_ymd_opt(focal.year(), focal.month(), 1).unwrap_or(focal);
            self.view_mode_changed_at = None;
            self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
            self.spatial_morph.start_discrete(
                false,
                focal,
                month_year,
                month_num,
                grid_anchor,
                clamped,
                Instant::now(),
            );
        } else if was_year {
            self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
            self.spatial_morph.cancel();
            self.prefs.view_mode = ViewMode::Grid;
            self.view_mode_changed_at = Some(Instant::now());
        } else if self.spatial_morph.active && prev_mode == ViewMode::Grid {
            let focal = self.spatial_morph.focal_date;
            let my = self.spatial_morph.month_year;
            let mn = self.spatial_morph.month_num;
            let ga = compute_grid_anchor_for_focal(focal, clamped);
            self.anchor_date = ga;
            self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
            self.spatial_morph
                .start_discrete(false, focal, my, mn, ga, clamped, Instant::now());
        }
        self.day_peek = None;
        self.span_menu_open = false;
        self.view_menu_sub = None;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        self.wheel_pan_px = 0.0;
        self.pan_settle = None;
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
        // 日历视图连续缩放链：1天 ↔ 3天 ↔ 5天 ↔ 7天 ↔ 8天 ↔ 14天 ↔ 月 ↔ 年
        let txt = UiText::of(self.prefs.lang);
        match self.prefs.view_mode {
            ViewMode::Year => {
                if delta_dir > 0 {
                    self.set_view_mode(ViewMode::Month, cx);
                    self.flash_zoom_hud(false, txt.pref_view_month.to_string(), 30, 0.0, cx);
                } else {
                    self.flash_zoom_hud(
                        false,
                        txt.pref_view_year.to_string(),
                        365,
                        delta_dir as f32,
                        cx,
                    );
                    cx.notify();
                }
                return;
            }
            ViewMode::Month => {
                if delta_dir > 0 {
                    let top_days = DAY_SPAN_OPTIONS[DAY_SPAN_OPTIONS.len() - 1];
                    self.set_days_count_with_hud(top_days, true, cx);
                } else {
                    self.set_view_mode(ViewMode::Year, cx);
                    self.flash_zoom_hud(false, txt.pref_view_year.to_string(), 365, 0.0, cx);
                }
                return;
            }
            _ => {}
        }
        let cur = self.prefs.days_count.clamp(1, 14);
        if delta_dir < 0 && cur >= DAY_SPAN_OPTIONS[DAY_SPAN_OPTIONS.len() - 1] {
            self.set_view_mode(ViewMode::Month, cx);
            self.flash_zoom_hud(false, txt.pref_view_month.to_string(), 30, 0.0, cx);
            return;
        }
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
            self.density_slider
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
            || self.updater.modal_open
            || self.is_conflict_sheet_open()
            || self.prefs_window_open
            || self.view_menu_open
            || self.pending_recurring_action.is_some()
            || self.event_context_menu.is_some()
            || self.draft.is_some()
            || self.nl_mode == NlMode::Composing
            || self.drag.is_some()
        {
            return;
        }
        // 用户手动滚轮立即中断自动定位滚动（100% 可中断）
        self.grid_scroll_anim = None;

        let ctrl = ev.modifiers.control || ev.modifiers.platform;
        let alt = ev.modifiers.alt;
        if !ctrl && !alt {
            // 日/网格视图：支持触控板双指横滑（1:1 逐日连续跟手平移）及 Windows 标准 Shift+滚轮水平移日
            if self.prefs.view_mode == ViewMode::Grid {
                let (raw_dx, raw_dy, is_pixels) = match ev.delta {
                    ScrollDelta::Lines(p) => (p.x, p.y, false),
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), true),
                };
                let is_shift = ev.modifiers.shift;
                let is_horiz =
                    is_shift || (raw_dx.abs() > raw_dy.abs() * 1.15 && raw_dx.abs() > 0.01);
                if is_horiz {
                    cx.stop_propagation();
                    let delta_val = if is_shift && raw_dx.abs() < raw_dy.abs() {
                        raw_dy
                    } else {
                        raw_dx
                    };
                    if delta_val.abs() < 0.01 {
                        return;
                    }
                    let col_w = self.grid_column_width_px();
                    if is_pixels && self.prefs.grid_scroll_step == GridScrollStep::OneDay {
                        // 1:1 像素级跟手连续传送带：滑满一列无缝推进 1 天，零顿挫、不丢“今天”上下文
                        if self.wheel_pan_px.abs() < 0.01 {
                            let cur_settle = self.current_pan_settle_px();
                            if cur_settle.abs() > 0.1 {
                                self.wheel_pan_px = cur_settle;
                                self.pan_settle = None;
                            }
                        }
                        self.wheel_pan_px =
                            (self.wheel_pan_px + delta_val).clamp(-col_w * 2.8, col_w * 2.8);
                        let mut anchor_moved = false;
                        while self.wheel_pan_px <= -col_w {
                            self.wheel_pan_px += col_w;
                            self.anchor_date += Duration::days(1);
                            self.selected_date += Duration::days(1);
                            anchor_moved = true;
                        }
                        while self.wheel_pan_px >= col_w {
                            self.wheel_pan_px -= col_w;
                            self.anchor_date -= Duration::days(1);
                            self.selected_date -= Duration::days(1);
                            anchor_moved = true;
                        }
                        self.mini_month = NaiveDate::from_ymd_opt(
                            self.anchor_date.year(),
                            self.anchor_date.month(),
                            1,
                        )
                        .unwrap_or(self.anchor_date);
                        if anchor_moved && self.nl_mode != NlMode::Idle {
                            self.refresh_nl_solver(cx);
                        }
                        self.schedule_wheel_pan_settle(col_w, cx);
                        cx.notify();
                    } else {
                        // 离散滚轮（Shift+滚轮 / 倾斜滚轮）或半页/整页步进
                        let now = Instant::now();
                        let min_ms = if self.prefs.grid_scroll_step == GridScrollStep::OneDay {
                            75
                        } else {
                            200
                        };
                        if self
                            .grid_hwheel_at
                            .is_some_and(|prev| now.duration_since(prev).as_millis() < min_ms)
                        {
                            return;
                        }
                        self.grid_hwheel_at = Some(now);
                        if delta_val < 0.0 {
                            self.shift_grid_by_scroll_step(1, cx);
                        } else {
                            self.shift_grid_by_scroll_step(-1, cx);
                        }
                    }
                }
            }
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

            let mut trigger_dir: Option<i32> = None;
            if is_discrete_lines && steps.abs() >= 0.65 {
                // 标准机械滚轮 1 格即刻响应 1 档，零残余累加防连跳
                self.alt_wheel_accum = 0.0;
                trigger_dir = Some(if steps > 0.0 { 1 } else { -1 });
            } else {
                // 精密触控板 / 无极滚轮平滑累加跨阈步进
                self.alt_wheel_accum += steps;
                const THRESH: f32 = 0.78;
                if self.alt_wheel_accum.abs() >= THRESH {
                    let dir = if self.alt_wheel_accum > 0.0 { 1 } else { -1 };
                    self.alt_wheel_accum -= (dir as f32) * THRESH;
                    trigger_dir = Some(dir);
                }
            }
            if let Some(dir) = trigger_dir {
                if !self.spatial_morph.active {
                    if self.prefs.view_mode == ViewMode::Month && dir > 0 {
                        if let Some(day) = self.month_date_at_point(ev.position) {
                            self.selected_date = day;
                        }
                    } else if self.prefs.view_mode == ViewMode::Grid
                        && dir < 0
                        && self.prefs.days_count >= DAY_SPAN_OPTIONS[DAY_SPAN_OPTIONS.len() - 1]
                    {
                        self.selected_date = self.grid_date_at_point(ev.position);
                    }
                }
                self.step_days_span(dir, cx);
            }
        }
    }

    #[inline]
    pub(crate) fn should_emit_glass_blobs(&self, view: ViewMode) -> bool {
        if !self.spatial_morph.active {
            return true;
        }
        match view {
            ViewMode::Grid => !self.spatial_morph.is_month_dominant(),
            ViewMode::Month => self.spatial_morph.is_month_dominant(),
            _ => false,
        }
    }

    /// 网格正在向月视图退场（非手势拖曳）时为 `true`，供网格跳过鼠标/滚轮命中盒以免遮挡下层入场月视图点击。
    #[inline]
    pub(crate) fn is_grid_morph_exiting(&self) -> bool {
        self.spatial_morph.active
            && !self.spatial_morph.dragging
            && self.spatial_morph.target >= 0.5
    }

    fn month_date_at_point(&self, pos: Point<Pixels>) -> Option<NaiveDate> {
        let bounds = self.month_grid_bounds.get();
        let mw = f32::from(bounds.size.width);
        let mh = f32::from(bounds.size.height);
        if mw <= 10.0 || mh <= 10.0 {
            return None;
        }
        if pos.x < bounds.origin.x
            || pos.x > bounds.origin.x + bounds.size.width
            || pos.y < bounds.origin.y
            || pos.y > bounds.origin.y + bounds.size.height
        {
            return None;
        }
        let grid = month_grid_dates(self.anchor_date.year(), self.anchor_date.month());
        let weeks = grid.len() / 7;
        if weeks == 0 {
            return None;
        }
        let col = ((f32::from(pos.x - bounds.origin.x) / (mw / 7.0)).floor() as isize)
            .clamp(0, 6) as usize;
        let row = ((f32::from(pos.y - bounds.origin.y) / (mh / weeks as f32)).floor() as isize)
            .clamp(0, weeks.saturating_sub(1) as isize) as usize;
        grid.get(row * 7 + col).copied()
    }

    fn grid_date_at_point(&self, pos: Point<Pixels>) -> NaiveDate {
        let days = self.visible_days();
        if days.is_empty() {
            return self.selected_date;
        }
        let content = self.grid_content_bounds.get();
        let cw = f32::from(content.size.width);
        if cw > 20.0
            && pos.x >= content.origin.x
            && pos.x <= content.origin.x + content.size.width
        {
            let idx = x_to_day_index(f32::from(pos.x - content.origin.x), cw, days.len());
            if let Some(&day) = days.get(idx) {
                return day;
            }
        }
        self.grid_focal_date_default()
    }

    fn grid_focal_date_default(&self) -> NaiveDate {
        let days = self.visible_days();
        if days.contains(&self.selected_date) {
            self.selected_date
        } else {
            self.anchor_date
        }
    }

    fn month_focal_date_default(&self) -> NaiveDate {
        let grid = month_grid_dates(self.anchor_date.year(), self.anchor_date.month());
        if grid.contains(&self.selected_date) {
            self.selected_date
        } else if grid.contains(&self.today) {
            self.today
        } else {
            self.anchor_date
        }
    }

    fn schedule_morph_release(&mut self, cx: &mut Context<Self>) {
        self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
        let expected_gen = self.morph_release_gen;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(140))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.morph_release_gen == expected_gen
                    && this.spatial_morph.active
                    && this.spatial_morph.dragging
                {
                    this.release_spatial_morph(cx);
                }
            });
        })
        .detach();
    }

    fn release_spatial_morph(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let commit_month = self.spatial_morph.release_gesture(now);
        let focal = self.spatial_morph.focal_date;
        let target_mode = if commit_month {
            ViewMode::Month
        } else {
            ViewMode::Grid
        };
        if self.prefs.view_mode != target_mode {
            self.prefs.view_mode = target_mode;
            self.selected_date = focal;
            if commit_month {
                self.anchor_date = if focal.year() == self.spatial_morph.month_year
                    && focal.month() == self.spatial_morph.month_num
                {
                    focal
                } else {
                    NaiveDate::from_ymd_opt(
                        self.spatial_morph.month_year,
                        self.spatial_morph.month_num,
                        1,
                    )
                    .unwrap_or(focal)
                };
                self.mini_month = NaiveDate::from_ymd_opt(
                    self.spatial_morph.month_year,
                    self.spatial_morph.month_num,
                    1,
                )
                .unwrap_or(self.anchor_date);
                self.nl_mode = NlMode::Idle;
            } else {
                self.anchor_date = self.spatial_morph.grid_anchor;
                self.mini_month =
                    NaiveDate::from_ymd_opt(focal.year(), focal.month(), 1).unwrap_or(focal);
            }
            self.span_menu_open = false;
            self.view_menu_sub = None;
            self.day_peek = None;
            self.nav_slide = None;
            self.pan_settle = None;
            self.wheel_pan_px = 0.0;
            self.view_mode_changed_at = None;
            self.numeric_rolls.reset("header-title");
            self.schedule_prefs_save(cx);

            let txt = UiText::of(self.prefs.lang);
            if commit_month {
                self.flash_zoom_hud(false, txt.pref_view_month.to_string(), 30, 0.0, cx);
            } else {
                let days = self.prefs.days_count.clamp(1, 14);
                let label = UiText::span_trigger_label(self.prefs.lang, days);
                self.flash_zoom_hud(false, label, days as i32, 0.0, cx);
            }
        }
        cx.notify();
    }

    /// 精密触控板双指捏合手势：
    /// - 变形进行态：100% 随时空中捕获、1:1 跟随指尖并由 140ms 防抖或 `TouchPhase::Ended` 动量落地；
    /// - 网格视图：先平滑缩放行高密度，触及 `MIN_HOUR_HEIGHT` 后继续向内捏合突破阻力阈值无缝进入月视图空间变形；
    /// - 月视图：向外张开（`delta > 0`）以指针命中日期为空间锚点 1:1 展开回时间轴。
    pub(crate) fn handle_calendar_pinch(
        &mut self,
        ev: &PinchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.onboarding_open
            || self.updater.modal_open
            || self.is_conflict_sheet_open()
            || self.prefs_window_open
            || self.pending_recurring_action.is_some()
            || self.event_context_menu.is_some()
            || self.draft.is_some()
            || self.nl_mode == NlMode::Composing
            || self.drag.is_some()
        {
            return;
        }
        match ev.phase {
            TouchPhase::Ended => {
                if self.spatial_morph.active && self.spatial_morph.dragging {
                    cx.stop_propagation();
                    self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
                    self.release_spatial_morph(cx);
                } else {
                    self.spatial_morph.reset_overshoot();
                }
                return;
            }
            TouchPhase::Cancelled => {
                if self.spatial_morph.active && self.spatial_morph.dragging {
                    cx.stop_propagation();
                    self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
                    let stay_month = self.prefs.view_mode == ViewMode::Month;
                    self.spatial_morph
                        .cancel_gesture_back(stay_month, Instant::now());
                    cx.notify();
                } else {
                    self.spatial_morph.reset_overshoot();
                }
                return;
            }
            TouchPhase::Started | TouchPhase::Moved => {}
        }
        if !ev.delta.is_finite() || ev.delta.abs() < 0.0005 {
            return;
        }
        cx.stop_propagation();
        let now = Instant::now();

        // 1. 正在空间变形（在途弹簧或跟手拖曳）：直接从实时 t 1:1 捕获接管
        if self.spatial_morph.active {
            let focal = self.spatial_morph.focal_date;
            let my = self.spatial_morph.month_year;
            let mn = self.spatial_morph.month_num;
            let ga = self.spatial_morph.grid_anchor;
            let dc = self.spatial_morph.grid_days_count;
            self.spatial_morph.begin_or_update_gesture(
                -ev.delta * 1.65,
                self.prefs.view_mode == ViewMode::Month,
                focal,
                my,
                mn,
                ga,
                dc,
                now,
            );
            self.schedule_morph_release(cx);
            cx.notify();
            return;
        }

        match self.prefs.view_mode {
            ViewMode::Grid => {
                if self.prefs.hour_height <= MIN_HOUR_HEIGHT + 0.25 && ev.delta < 0.0 {
                    let overshoot = self.spatial_morph.accumulate_overshoot(-ev.delta, now);
                    if overshoot >= 0.12 {
                        let focal = self.grid_date_at_point(ev.position);
                        let days_count = self.prefs.days_count.clamp(1, 14);
                        self.selected_date = focal;
                        self.mini_month =
                            NaiveDate::from_ymd_opt(focal.year(), focal.month(), 1)
                                .unwrap_or(focal);
                        let excess = (overshoot - 0.12).max(-ev.delta);
                        self.spatial_morph.reset_overshoot();
                        self.view_mode_changed_at = None;
                        self.spatial_morph.begin_or_update_gesture(
                            (excess * 1.65).max(0.01),
                            false,
                            focal,
                            focal.year(),
                            focal.month(),
                            self.anchor_date,
                            days_count,
                            now,
                        );
                        self.schedule_morph_release(cx);
                        cx.notify();
                    } else {
                        let ratio = (self.prefs.hour_height / DEFAULT_HOUR_HEIGHT).clamp(0.4, 2.0);
                        let resist = rubberband(overshoot, 0.12);
                        let bump = -(0.65 + (resist / 0.12) * 1.15);
                        self.flash_zoom_hud(
                            true,
                            format!("{ratio:.1}×"),
                            (ratio * 10.0).round() as i32,
                            bump,
                            cx,
                        );
                        cx.notify();
                    }
                } else {
                    self.spatial_morph.reset_overshoot();
                    self.zoom_density_by_wheel(ev.delta * 6.5, ev.position, window, cx);
                }
            }
            ViewMode::Month => {
                if ev.delta > 0.0 {
                    let focal = self
                        .month_date_at_point(ev.position)
                        .unwrap_or_else(|| self.month_focal_date_default());
                    let days_count = self.prefs.days_count.clamp(1, 14);
                    let grid_anchor = compute_grid_anchor_for_focal(focal, days_count);
                    let month_year = self.anchor_date.year();
                    let month_num = self.anchor_date.month();
                    self.day_peek = None;
                    self.day_marker = None;
                    self.span_menu_open = false;
                    self.view_mode_changed_at = None;
                    self.spatial_morph.begin_or_update_gesture(
                        -ev.delta * 1.65,
                        true,
                        focal,
                        month_year,
                        month_num,
                        grid_anchor,
                        days_count,
                        now,
                    );
                    self.schedule_morph_release(cx);
                    cx.notify();
                }
            }
            _ => {
                self.zoom_density_by_wheel(ev.delta * 6.5, ev.position, window, cx);
            }
        }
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

    fn grid_column_width_px(&self) -> f32 {
        let days_f = if self.prefs.view_mode == ViewMode::ScreenTime {
            7.0
        } else {
            self.prefs.days_count.clamp(1, 14) as f32
        };
        let measured = f32::from(self.grid_content_bounds.get().size.width);
        if measured > 80.0 {
            (measured / days_f).max(36.0)
        } else {
            (960.0 / days_f).max(64.0)
        }
    }

    fn schedule_wheel_pan_settle(&mut self, col_w: f32, cx: &mut Context<Self>) {
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        let req_gen = self.wheel_pan_gen;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(115))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.wheel_pan_gen != req_gen || this.drag.is_some() {
                    return;
                }
                let rem = this.wheel_pan_px;
                this.wheel_pan_px = 0.0;
                if rem.abs() < 0.25 {
                    cx.notify();
                    return;
                }
                let cw = col_w.max(36.0);
                // 滑过 35% 列宽即自然吸合至相邻整天，否则轻柔回弹归位
                let mut anchor_moved = false;
                let settle_from = if rem <= -cw * 0.35 {
                    this.anchor_date += Duration::days(1);
                    this.selected_date += Duration::days(1);
                    anchor_moved = true;
                    this.mini_month = NaiveDate::from_ymd_opt(
                        this.anchor_date.year(),
                        this.anchor_date.month(),
                        1,
                    )
                    .unwrap_or(this.anchor_date);
                    rem + cw
                } else if rem >= cw * 0.35 {
                    this.anchor_date -= Duration::days(1);
                    this.selected_date -= Duration::days(1);
                    anchor_moved = true;
                    this.mini_month = NaiveDate::from_ymd_opt(
                        this.anchor_date.year(),
                        this.anchor_date.month(),
                        1,
                    )
                    .unwrap_or(this.anchor_date);
                    rem - cw
                } else {
                    rem
                };
                if anchor_moved && this.nl_mode != NlMode::Idle {
                    this.refresh_nl_solver(cx);
                }
                if settle_from.abs() > 0.25 {
                    this.pan_settle = Some((settle_from, Instant::now()));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn current_pan_settle_px(&self) -> f32 {
        let Some((x0, at)) = self.pan_settle else {
            return 0.0;
        };
        let t = at.elapsed().as_secs_f32().max(0.0);
        const OMEGA: f32 = 15.5;
        let x = x0 * (1.0 + OMEGA * t) * (-OMEGA * t).exp();
        if x.abs() < 0.25 || t > 0.55 {
            0.0
        } else {
            x
        }
    }

    fn current_nav_slide_px(&self) -> f32 {
        let Some((x0, at)) = self.nav_slide else {
            return 0.0;
        };
        let t = at.elapsed().as_secs_f32().max(0.0);
        const OMEGA: f32 = 19.5;
        let x = x0 * (1.0 + OMEGA * t) * (-OMEGA * t).exp();
        if x.abs() < 0.25 || t > 0.42 {
            0.0
        } else {
            x
        }
    }

    /// 触发可中断的方向性导航动效：
    /// - 顶栏 `< | 今天 | >` 胶囊即时方向微推与弹簧归位；
    /// - 网格按精确列宽（1 天 = 精确 1.0× 列宽零跳变传送带，多天按比例平滑滑入）复用多列真实缓冲；
    /// - 月 / 年 / 议程 / 屏幕时间其他子视图以临界阻尼短程滑入 + 轻柔显影，连点可原地叠加反转。
    fn trigger_nav_motion(&mut self, dir: i8, btn_idx: u8, boundary_bump: bool) {
        self.trigger_nav_motion_with_steps(dir, btn_idx, boundary_bump, 1);
    }

    fn trigger_nav_motion_with_steps(
        &mut self,
        dir: i8,
        btn_idx: u8,
        boundary_bump: bool,
        step_days: i64,
    ) {
        let now = Instant::now();
        self.nav_kick = Some((btn_idx, now, boundary_bump));
        if dir == 0 || boundary_bump {
            return;
        }
        let use_grid_pan = self.prefs.view_mode == ViewMode::Grid
            || (self.prefs.view_mode == ViewMode::ScreenTime
                && self.prefs.screen_time_range == ScreenTimeRange::Week);
        if use_grid_pan {
            let col_w = self.grid_column_width_px();
            let impulse_cols = if self.prefs.view_mode == ViewMode::Grid && step_days <= 1 {
                // 1 天步进严格匹配 1.00× 列宽：每一列从原本的精确像素位置丝滑滑向新列位，零瞬移！
                1.0_f32
            } else {
                (step_days.max(1) as f32).min(2.2)
            };
            let max_pan = (col_w * 2.85).max(80.0);
            let cur = self.current_pan_settle_px() + self.wheel_pan_px;
            self.wheel_pan_px = 0.0;
            let next = (cur + (dir as f32) * col_w * impulse_cols).clamp(-max_pan, max_pan);
            self.pan_settle = Some((next, now));
        } else {
            let base = match self.prefs.view_mode {
                ViewMode::Month => 46.0,
                ViewMode::Year => 40.0,
                ViewMode::Agenda => 36.0,
                _ => 42.0,
            };
            let cur = self.current_nav_slide_px();
            let next = (cur + (dir as f32) * base).clamp(-76.0, 76.0);
            self.nav_slide = Some((next, now));
        }
    }

    /// 评估当前帧非网格视图的方向性水平过渡 `(offset_x_px, opacity)`（临界阻尼，静止 0% CPU）。
    pub(crate) fn evaluate_nav_slide(
        &mut self,
        reduce: bool,
        window: &mut Window,
    ) -> (f32, f32) {
        let Some((x0, at)) = self.nav_slide else {
            return (0.0, 1.0);
        };
        if reduce {
            self.nav_slide = None;
            return (0.0, 1.0);
        }
        let t = at.elapsed().as_secs_f32().max(0.0);
        const OMEGA: f32 = 19.5;
        let x = x0 * (1.0 + OMEGA * t) * (-OMEGA * t).exp();
        let op = (0.64 + 0.36 * smoothstep(0.0, 0.13, t)).clamp(0.64, 1.0);
        if (x.abs() < 0.25 && t > 0.14) || t > 0.42 {
            self.nav_slide = None;
            return (0.0, 1.0);
        }
        window.request_animation_frame();
        (x, op)
    }

    /// 评估顶栏 `< | 今天 | >` 导航按钮微推回弹：`(prev_dx, today_dy, next_dx, today_tint)`。
    fn evaluate_nav_kick(
        &mut self,
        reduce: bool,
        window: &mut Window,
    ) -> (f32, f32, f32, f32) {
        let Some((btn, at, boundary_bump)) = self.nav_kick else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        if reduce {
            self.nav_kick = None;
            return (0.0, 0.0, 0.0, 0.0);
        }
        let t = at.elapsed().as_secs_f32().max(0.0);
        if t > 0.32 {
            self.nav_kick = None;
            return (0.0, 0.0, 0.0, 0.0);
        }
        window.request_animation_frame();
        let peak_t = 0.045_f32;
        let impulse = if t <= peak_t {
            smoothstep(0.0, peak_t, t)
        } else {
            let dt = t - peak_t;
            (1.0 + 23.0 * dt) * (-23.0 * dt).exp()
        };
        match btn {
            0 => (-3.2 * impulse, 0.0, 0.0, 0.0),
            1 => {
                let tint = (1.0 - smoothstep(0.04, 0.30, t)).clamp(0.0, 1.0);
                (0.0, 1.6 * impulse, 0.0, tint)
            }
            2 => {
                let amp = if boundary_bump { 2.2 } else { 3.2 };
                (0.0, 0.0, amp * impulse, 0.0)
            }
            _ => (0.0, 0.0, 0.0, 0.0),
        }
    }

    /// 网格水平滚轮（`Shift+滚轮` / 倾斜滚轮）按「滚动距离」设置推进（1 天 / 半页 / 整页）。
    fn shift_grid_by_scroll_step(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.day_peek = None;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        let btn_idx = if delta < 0 { 0 } else { 2 };
        let dir = delta.signum() as i8;
        let step = self.prefs.grid_scroll_step.step_days(self.prefs.days_count);
        self.anchor_date += Duration::days(delta * step);
        self.selected_date = self.anchor_date;
        self.mini_month =
            NaiveDate::from_ymd_opt(self.anchor_date.year(), self.anchor_date.month(), 1)
                .unwrap_or(self.anchor_date);
        self.trigger_nav_motion_with_steps(dir, btn_idx, false, step);
        if self.nl_mode != NlMode::Idle {
            self.refresh_nl_solver(cx);
        }
        cx.notify();
    }

    fn shift_window(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.day_peek = None;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        if self.spatial_morph.active {
            self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
            self.spatial_morph.cancel();
        }
        let btn_idx = if delta < 0 { 0 } else { 2 };
        let dir = delta.signum() as i8;
        match self.prefs.view_mode {
            ViewMode::ScreenTime => {
                if delta > 0 && !self.screen_time_can_go_next() {
                    self.trigger_nav_motion(0, 2, true);
                    cx.notify();
                    return;
                }
                match self.prefs.screen_time_range {
                    ScreenTimeRange::Day => {
                        self.anchor_date =
                            (self.anchor_date + Duration::days(delta)).min(self.today);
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
            }
            ViewMode::Month => {
                self.anchor_date = shift_months(self.anchor_date, delta as i32);
            }
            ViewMode::Year => {
                self.anchor_date = shift_months(self.anchor_date, (delta * 12) as i32);
            }
            ViewMode::Grid => {
                let step = self.prefs.days_count.clamp(1, 14) as i64;
                self.anchor_date += Duration::days(delta * step);
                self.selected_date = self.anchor_date;
                self.mini_month =
                    NaiveDate::from_ymd_opt(self.anchor_date.year(), self.anchor_date.month(), 1)
                        .unwrap_or(self.anchor_date);
                self.trigger_nav_motion_with_steps(dir, btn_idx, false, step);
                if self.nl_mode != NlMode::Idle {
                    self.refresh_nl_solver(cx);
                }
                cx.notify();
                return;
            }
            ViewMode::Agenda => {
                let step = self.prefs.days_count.clamp(1, 14) as i64;
                self.anchor_date += Duration::days(delta * step);
            }
        }
        self.selected_date = self.anchor_date;
        self.mini_month =
            NaiveDate::from_ymd_opt(self.anchor_date.year(), self.anchor_date.month(), 1)
                .unwrap_or(self.anchor_date);
        self.trigger_nav_motion(dir, btn_idx, false);
        if self.nl_mode != NlMode::Idle {
            self.refresh_nl_solver(cx);
        }
        cx.notify();
    }

    fn jump_today(&mut self, cx: &mut Context<Self>) {
        self.day_peek = None;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        if self.spatial_morph.active {
            self.morph_release_gen = self.morph_release_gen.wrapping_add(1);
            self.spatial_morph.cancel();
        }
        if self.prefs.screen_time_enabled
            && (self.prefs.view_mode == ViewMode::ScreenTime || self.prefs.grid_compare_screen_time)
        {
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
        let prev_anchor = self.anchor_date;
        let today = Local::now().date_naive();
        let dir: i8 = match self.prefs.view_mode {
            ViewMode::Month => (today.year(), today.month())
                .cmp(&(prev_anchor.year(), prev_anchor.month()))
                as i8,
            ViewMode::Year => today.year().cmp(&prev_anchor.year()) as i8,
            ViewMode::ScreenTime => match self.prefs.screen_time_range {
                ScreenTimeRange::Month => (today.year(), today.month())
                    .cmp(&(prev_anchor.year(), prev_anchor.month()))
                    as i8,
                ScreenTimeRange::Year => today.year().cmp(&prev_anchor.year()) as i8,
                _ => today.cmp(&prev_anchor) as i8,
            },
            _ => today.cmp(&prev_anchor) as i8,
        };
        self.today = today;
        self.anchor_date = today;
        self.selected_date = today;
        self.mini_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        self.trigger_nav_motion(dir, 1, false);
        if self.nl_mode != NlMode::Idle {
            self.refresh_nl_solver(cx);
        }
        cx.notify();
    }

    // ───────────────────────── 自然语言约束排期引擎 ─────────────────────────

    pub(crate) fn open_nl_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.density_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.day_end_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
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
        // 每次输入或刷新时同步实时当前分钟，确保「30分钟后打电话」精确到分钟
        let now = Local::now();
        self.today = now.date_naive();
        self.now_mins = (now.hour() * 60 + now.minute()) as u16;

        let raw = self.nl_input.read(cx).value().to_string();
        let mut spec = parse_nl_schedule_at(&raw, self.today, self.now_mins, self.prefs.lang);
        if let Some(target) = self.nl_target_override {
            spec.target = target;
            if target == NlTargetKind::Todo {
                spec.all_day = false;
            }
        }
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
        if let Some(rec) = self.nl_recurrence_override {
            spec.recurrence = rec;
        }
        if let Some(ref rule_ovr) = self.nl_recurrence_rule_override {
            spec.recurrence_rule = rule_ovr.clone();
        }
        if !spec.recurrence.is_recurring() {
            spec.recurrence_rule = None;
        }
        if let Some(prio) = self.nl_priority_override {
            spec.priority = Some(prio);
        }
        if let Some(due_opt) = self.nl_due_date_override {
            spec.date = due_opt;
            spec.no_date = due_opt.is_none();
        }
        if let Some(all_day) = self.nl_all_day_override {
            if spec.target == NlTargetKind::Event {
                spec.all_day = all_day;
            }
        }
        if spec.target == NlTargetKind::Event && spec.all_day {
            spec.time = None;
            spec.prep_mins = None;
            spec.followup_mins = None;
        }
        if spec.target == NlTargetKind::Todo {
            spec.all_day = false;
            if self.nl_skip_schedule_override {
                spec.time = None;
            }
        }
        if let Some(col) = self.nl_color_override {
            spec.color = col;
            spec.has_explicit_color = true;
        } else if spec.target == NlTargetKind::Todo
            && spec.priority == Some(2)
            && !spec.has_explicit_color
        {
            spec.color = CalendarColor::Coral;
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

    pub(crate) fn set_nl_target(&mut self, target: NlTargetKind, cx: &mut Context<Self>) {
        self.nl_target_override = Some(target);
        if target == NlTargetKind::Todo {
            self.nl_all_day_override = Some(false);
        } else {
            self.nl_all_day_override = None;
            self.nl_skip_schedule_override = false;
        }
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn toggle_nl_all_day(&mut self, cx: &mut Context<Self>) {
        let next = !self.nl_spec.all_day;
        self.nl_all_day_override = Some(next);
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn cycle_nl_recurrence(&mut self, cx: &mut Context<Self>) {
        let next = match self.nl_spec.recurrence {
            Recurrence::None => Recurrence::Daily,
            Recurrence::Daily => Recurrence::Weekdays,
            Recurrence::Weekdays => Recurrence::Weekly,
            Recurrence::Weekly => Recurrence::Monthly,
            Recurrence::Monthly => Recurrence::Yearly,
            Recurrence::Yearly => Recurrence::None,
        };
        self.nl_recurrence_override = Some(next);
        self.nl_recurrence_rule_override = Some(None);
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn set_nl_priority(&mut self, prio: u8, cx: &mut Context<Self>) {
        self.nl_priority_override = Some(prio);
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn set_nl_due_date(&mut self, due: Option<NaiveDate>, cx: &mut Context<Self>) {
        self.nl_due_date_override = Some(due);
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    pub(crate) fn toggle_nl_todo_schedule(&mut self, cx: &mut Context<Self>) {
        self.nl_skip_schedule_override = !self.nl_skip_schedule_override;
        self.nl_nudge_at = Some(Instant::now());
        self.refresh_nl_solver(cx);
    }

    fn reset_nl_composer_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nl_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.nl_day_soft_override = None;
        self.nl_time_soft_override = None;
        self.nl_duration_override = None;
        self.nl_prep_override = None;
        self.nl_followup_override = None;
        self.nl_color_override = None;
        self.nl_target_override = None;
        self.nl_all_day_override = None;
        self.nl_priority_override = None;
        self.nl_recurrence_override = None;
        self.nl_recurrence_rule_override = None;
        self.nl_due_date_override = None;
        self.nl_skip_schedule_override = false;
        self.nl_candidates.clear();
        self.nl_hover_candidate = None;
        self.nl_mode = NlMode::Idle;
    }

    pub(crate) fn set_color_scheme(&mut self, scheme: ColorScheme, cx: &mut Context<Self>) {
        if self.prefs.color_scheme == scheme {
            return;
        }
        self.prefs.color_scheme = scheme;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_day_end_hour(&mut self, end_hour: u8, cx: &mut Context<Self>) {
        let clamped = end_hour.clamp(24, day0_core::model::MAX_DAY_END_HOUR);
        self.day_end_slider
            .update(cx, |s, cx| s.sync_value(clamped as f32, cx));
        if self.prefs.day_end_hour == clamped {
            return;
        }
        self.prefs.day_end_hour = clamped;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    fn focus_created_event_card(&mut self, event_id: String, day: NaiveDate, start_min: Option<u16>) {
        self.selected_date = day;
        if !self.visible_days().contains(&day) {
            self.anchor_date = day;
            self.mini_month = NaiveDate::from_ymd_opt(day.year(), day.month(), 1).unwrap_or(day);
        }
        self.focus_spotlight = Some((event_id, day, Instant::now()));
        if self.prefs.view_mode == ViewMode::Grid {
            if let Some(sm) = start_min {
                let from_y = (-f32::from(self.grid_scroll.offset().y)).max(0.0);
                let vp_h = f32::from(self.grid_viewport_bounds.get().size.height).max(400.0);
                let card_center_y = ((sm as f32 + 30.0) / 60.0) * self.prefs.hour_height;
                let total_h = self.prefs.hour_height * self.prefs.clamped_day_end_hour() as f32;
                let max_scroll = (total_h - vp_h).max(0.0);
                let to_y = (card_center_y - vp_h * 0.38).clamp(0.0, max_scroll);
                if (to_y - from_y).abs() > 2.0 {
                    self.grid_scroll_anim = Some((from_y, to_y, Instant::now()));
                }
            }
        }
    }

    fn apply_nl_text_rewrite(
        &mut self,
        next_text: String,
        flash_kind: NlTokenKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

        // 1. 待办模式且未指定排期时段：直接创建待办并滑入右侧抽屉高亮
        if self.nl_spec.target == NlTargetKind::Todo && self.nl_spec.time.is_none() {
            self.commit_nl_todo(None, window, cx);
            return;
        }

        if self.nl_candidates.is_empty() {
            return;
        }

        // 2. 精确单点无冲突（含全天日程 / 相对时刻 / 精确时刻待办）：回车一步创建
        if self.nl_spec.is_exact_single()
            && self.nl_candidates.len() == 1
            && self.nl_candidates[0].tier == CandidateTier::Perfect
        {
            self.commit_nl_candidate(self.nl_candidates[0].id, window, cx);
            return;
        }

        // 3. 模糊时段 / 软约束 / 多候选：切入主网格沉浸式落位选择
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

    pub(crate) fn commit_nl_todo(
        &mut self,
        cand: Option<SlotCandidate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let title = if self.nl_spec.title.is_empty() {
            txt.untitled_event.to_string()
        } else {
            self.nl_spec.title.clone()
        };
        let notes = self.nl_spec.composed_notes(lang);
        let todo_id = format!("todo-{}", uuid::Uuid::new_v4().simple());

        let nl_rec_rule = if self.nl_spec.recurrence.is_recurring() {
            self.nl_spec
                .recurrence_rule
                .clone()
                .and_then(RecurrenceRule::normalized)
        } else {
            None
        };
        let linked_event = cand.as_ref().map(|c| CalendarEvent {
            id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
            title: title.clone(),
            notes: notes.clone(),
            start_date: c.date,
            end_date: c.date,
            all_day: false,
            start_min: c.start_min,
            end_min: c.end_min,
            color: self.nl_spec.color,
            recurrence: self.nl_spec.recurrence,
            todo_id: Some(todo_id.clone()),
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: nl_rec_rule.clone(),
            recurrence_parent_id: None,
            original_start_date: None,
        });

        let due_date = cand.as_ref().map(|c| c.date).or(self.nl_spec.date);
        let todo = TodoItem {
            id: todo_id.clone(),
            title,
            notes,
            due_date,
            priority: self.nl_spec.priority.unwrap_or(0),
            color: self.nl_spec.color,
            completed: false,
            scheduled_event_id: linked_event.as_ref().map(|e| e.id.clone()),
            created_at_ms: Local::now().timestamp_millis(),
        };

        let mut saved_ev: Option<CalendarEvent> = None;
        if let Some(ev) = linked_event {
            if self.store.upsert_event(&ev).is_ok() {
                self.apply_event_upsert_in_mem(ev.clone());
                self.push_event_to_google_if_connected(ev.clone(), cx);
                saved_ev = Some(ev);
            }
        }
        if self.store.upsert_todo(&todo).is_ok() {
            self.todos.insert(0, todo.clone());
            self.bump_todos_rev();
            self.note_local_data_edit(cx);
            self.todo_arrival = Some((todo_id, Instant::now()));
            self.todo_filter = TodoFilter::Active;
            if !self.prefs.todo_open {
                self.prefs.todo_open = true;
                self.store.save_prefs(&self.prefs);
            }
            self.history.push(UndoAction::CreateTodo {
                label: if saved_ev.is_some() {
                    "自然语言创建并排期待办"
                } else {
                    "自然语言新建待办"
                },
                created_todo: todo,
                linked_event: saved_ev.clone(),
            });
        }

        self.reset_nl_composer_state(window, cx);
        if let Some(ev) = saved_ev {
            self.focus_created_event_card(ev.id.clone(), ev.start_date, Some(ev.start_min));
            self.flash_hint(txt.nl_created_todo_sched_hint, cx);
        } else {
            self.flash_hint(txt.nl_created_todo_hint, cx);
        }
        window.focus(&self.focus_handle, cx);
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
        if self.nl_spec.target == NlTargetKind::Todo {
            self.commit_nl_todo(Some(cand), window, cx);
            return;
        }

        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let title = if self.nl_spec.title.is_empty() {
            txt.untitled_event.to_string()
        } else {
            self.nl_spec.title.clone()
        };
        let notes = self.nl_spec.composed_notes(lang);
        let all_day = self.nl_spec.all_day;

        let mut created: Vec<CalendarEvent> = Vec::with_capacity(2);
        let attached_prep_mins = if all_day {
            0
        } else {
            self.nl_spec.prep_mins.unwrap_or(0).min(MAX_PREP_MINS)
        };
        let attached_prep_kind = if attached_prep_mins == 0 {
            PrepKind::None
        } else {
            self.nl_spec.prep_kind.or_default_prep()
        };
        let nl_rec_rule = if self.nl_spec.recurrence.is_recurring() {
            self.nl_spec
                .recurrence_rule
                .clone()
                .and_then(RecurrenceRule::normalized)
        } else {
            None
        };
        let main_id = format!("ev-{}", uuid::Uuid::new_v4().simple());
        created.push(CalendarEvent {
            id: main_id.clone(),
            title: title.clone(),
            notes,
            start_date: cand.date,
            end_date: cand.date,
            all_day,
            start_min: if all_day { 0 } else { cand.start_min },
            end_min: if all_day { 0 } else { cand.end_min },
            color: self.nl_spec.color,
            recurrence: self.nl_spec.recurrence,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: false,
            prep_mins: attached_prep_mins,
            prep_kind: attached_prep_kind,
            striped: false,
            external_source: None,
            external_id: None,
            recurrence_rule: nl_rec_rule,
            recurrence_parent_id: None,
            original_start_date: None,
        });
        if !all_day {
            if let Some((fs, fe)) = cand.followup_slot {
                created.push(CalendarEvent {
                    id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                    title: format!("{title} {}", txt.nl_followup_suffix),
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
                    solid_accent: false,
                    prep_mins: 0,
                    prep_kind: PrepKind::None,
                    striped: false,
                    external_source: None,
                    external_id: None,
                    recurrence_rule: None,
                    recurrence_parent_id: None,
                    original_start_date: None,
                });
            }
        }

        let mut saved: Vec<CalendarEvent> = Vec::with_capacity(created.len());
        for ev in created {
            if self.store.upsert_event(&ev).is_ok() {
                self.apply_event_upsert_in_mem(ev.clone());
                self.push_event_to_google_if_connected(ev.clone(), cx);
                saved.push(ev);
            }
        }
        if !saved.is_empty() {
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::CreateBatch {
                label: "自然语言新建",
                created: saved,
            });
        }

        self.reset_nl_composer_state(window, cx);
        self.focus_created_event_card(main_id, cand.date, (!all_day).then_some(cand.start_min));
        window.focus(&self.focus_handle, cx);
        self.flash_hint(txt.nl_created_hint, cx);
    }

    // ───────────────────────── 日程编辑与撤销/重做 ─────────────────────────

    pub(crate) fn close_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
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
        let day_end_mins = self.prefs.day_end_mins();
        let eff_hi = draft.effective_max_end(day_end_mins);
        let max_dur = (eff_hi as i32 - draft.start_min as i32).clamp(15, 8 * 60);
        let raw = (rd.origin_duration as i32 + delta_mins).clamp(15, max_dur);
        let snapped = (((raw + step / 2) / step) * step).clamp(15, max_dur) as u16;
        if draft.duration_mins() != snapped {
            draft.set_duration(snapped, day_end_mins);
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

    pub(crate) fn delete_event_on(
        &mut self,
        id: &str,
        occ_date: Option<NaiveDate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ev) = self.events.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        if ev.recurrence.is_recurring() {
            let occ = occ_date.unwrap_or(ev.start_date);
            self.pending_recurring_action = Some(PendingRecurringAction::new(
                &ev,
                occ,
                RecurringMutationOp::Delete,
                "删除重复日程",
            ));
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }
        self.delete_event_by_id(id, cx);
    }

    pub(crate) fn delete_event_by_id(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(removed) = self.events.iter().find(|e| e.id == id).cloned() {
            if self.store.delete_event(id).is_ok() {
                self.events.retain(|e| e.id != id);
                self.bump_events_rev();
                let mut todos_touched = false;
                for todo in &mut self.todos {
                    if todo.scheduled_event_id.as_deref() == Some(id) {
                        todo.scheduled_event_id = None;
                        let _ = self.store.upsert_todo(todo);
                        todos_touched = true;
                    }
                }
                if todos_touched {
                    self.bump_todos_rev();
                }
                if self
                    .agenda_peek
                    .as_ref()
                    .is_some_and(|(pid, _)| pid == id)
                {
                    self.agenda_peek = None;
                }
                self.delete_event_from_google_if_connected(&removed, cx);
                self.note_local_data_edit(cx);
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
        self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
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
        let max_end = self.prefs.day_end_mins();
        self.draft = Some(EventDraft::new_range(date, start_min, end_min, max_end, anchor));
        self.prep_slider
            .update(cx, |s, cx| s.set_value(30.0, window, cx));
        self.draft_title_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.draft_notes_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        let title_focus = self.draft_title_input.read(cx).focus_handle(cx);
        window.focus(&title_focus, cx);
        cx.notify();
    }

    pub(crate) fn open_edit_event_on(
        &mut self,
        id: &str,
        occ_date: Option<NaiveDate>,
        anchor: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ev) = self.events.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.span_menu_open = false;
        self.event_context_menu = None;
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
        self.draft = Some(EventDraft::from_event_on(&ev, occ_date, anchor));
        let init_prep = if ev.prep_mins > 0 {
            (ev.prep_mins.min(MAX_PREP_MINS) as f32).clamp(5.0, MAX_PREP_MINS as f32)
        } else {
            30.0
        };
        self.prep_slider
            .update(cx, |s, cx| s.set_value(init_prep, window, cx));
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
        self.bump_events_rev();
        // 双向同步：日历内修改已排期卡片的标题/备注/颜色/日期/完成状态，实时回写关联待办
        if let Some(todo_id) = ev.todo_id.as_deref() {
            if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                todo.title = ev.title.clone();
                todo.notes = ev.notes.clone();
                todo.color = ev.color;
                todo.due_date = Some(ev.start_date);
                todo.completed = ev.completed;
                todo.scheduled_event_id = Some(ev.id.clone());
                let _ = self.store.upsert_todo(todo);
                self.bump_todos_rev();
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
            self.push_event_to_google_if_connected(next.clone(), cx);
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::UpsertEvent {
                label,
                before,
                after: next,
            });
            self.flash_hint(UiText::action_done_hint(self.prefs.lang, label), cx);
        }
    }

    /// 右键日程卡片统一入口：
    /// - 独立重复例外卡片弹出轻量右键菜单（切换样式 / 恢复为系列默认 / 删除）；
    /// - 重复主系列卡片切换视觉样式并弹出范围确认 Sheet；
    /// - 普通单次日程直接切换卡片视觉样式。
    pub(crate) fn handle_event_right_click(
        &mut self,
        event_id: &str,
        occ_date: Option<NaiveDate>,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.as_ref().is_some_and(|d| d.active) {
            return;
        }
        let Some(ev) = self.events.iter().find(|e| e.id == event_id) else {
            return;
        };
        if ev.is_recurring_exception() {
            self.event_context_menu = Some(EventContextMenu {
                event_id: event_id.to_string(),
                anchor,
            });
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }
        self.cycle_event_card_visual_on(event_id, occ_date, window, cx);
    }

    /// 右键单张日程卡片切换视觉样式（支持 Ctrl+Z 撤销与重复系列范围确认）：
    /// - 混合模式：柔和 → 色块 → 斜纹虚线 → 柔和；
    /// - 柔和 / 色块模式：常规 ↔ 斜纹虚线。
    pub(crate) fn cycle_event_card_visual_on(
        &mut self,
        event_id: &str,
        occ_date: Option<NaiveDate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag.as_ref().is_some_and(|d| d.active) {
            return;
        }
        let Some(before) = self.events.iter().find(|e| e.id == event_id).cloned() else {
            return;
        };
        let mut after = before.clone();
        match self.prefs.card_style {
            CardStyle::Mixed => {
                if !after.solid_accent && !after.striped {
                    after.solid_accent = true;
                    after.striped = false;
                } else if after.solid_accent && !after.striped {
                    after.solid_accent = false;
                    after.striped = true;
                } else {
                    after.solid_accent = false;
                    after.striped = false;
                }
            }
            CardStyle::Classic | CardStyle::Solid => {
                after.striped = !after.striped;
            }
        }
        if before.recurrence.is_recurring() {
            let occ = occ_date.unwrap_or(before.start_date);
            let span = (before.end_date - before.start_date).num_days().max(0);
            after.start_date = occ;
            after.end_date = occ + Duration::days(span);
            self.pending_recurring_action = Some(PendingRecurringAction::new(
                &before,
                occ,
                RecurringMutationOp::Update { event: after },
                "切换卡片样式",
            ));
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }
        if let Some(draft) = self.draft.as_mut() {
            if draft.id.as_deref() == Some(event_id) {
                draft.solid_accent = after.solid_accent;
                draft.striped = after.striped;
            }
        }
        if self.store.upsert_event(&after).is_ok() {
            let status_changed = after.striped != before.striped;
            self.apply_event_upsert_in_mem(after.clone());
            if status_changed {
                self.push_event_to_google_if_connected(after.clone(), cx);
            }
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::UpsertEvent {
                label: "切换卡片样式",
                before: Some(before),
                after,
            });
            cx.notify();
        }
    }

    /// 计算指定日期单元格的深色对比态插值进度（`0.0` = 跟随全局主题，`1.0` = 反向对比色；支持中途无缝折返）。
    pub(crate) fn month_dark_progress(&self, day: NaiveDate, reduce: bool) -> f32 {
        if !reduce {
            if let Some(&(from_t, to_t, at)) = self.month_dark_anims.get(&day) {
                let u = (at.elapsed().as_secs_f32() / 0.26).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - u).powi(3);
                return (from_t + (to_t - from_t) * ease).clamp(0.0, 1.0);
            }
        }
        if self.prefs.month_dark_days.contains(&day) {
            1.0
        } else {
            0.0
        }
    }

    /// 月视图右键日期格子空白区：切换该单日的深色/对比模式并触发平滑可中断过渡动画。
    pub(crate) fn toggle_month_day_dark(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.active) {
            return;
        }
        let reduce = cx.reduce_motion();
        let cur_t = self.month_dark_progress(day, reduce);
        let now_toggled = if self.prefs.month_dark_days.remove(&day) {
            false
        } else {
            self.prefs.month_dark_days.insert(day);
            true
        };
        if !reduce {
            let target_t = if now_toggled { 1.0 } else { 0.0 };
            self.month_dark_anims.insert(day, (cur_t, target_t, Instant::now()));
        } else {
            self.month_dark_anims.remove(&day);
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    /// 切换月视图定时事项的时间位置（标题前 / 标题后）。
    pub(crate) fn set_month_time_after_title(&mut self, after: bool, cx: &mut Context<Self>) {
        if self.prefs.month_time_after_title != after {
            self.prefs.month_time_after_title = after;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn toggle_view_menu(&mut self, cx: &mut Context<Self>) {
        self.view_menu_open = !self.view_menu_open;
        if !self.view_menu_open {
            self.view_menu_sub = None;
        } else {
            self.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
            self.span_menu_open = false;
            self.settings_open = false;
            self.day_peek = None;
            self.day_marker = None;
        }
        cx.notify();
    }

    pub(crate) fn close_view_menu(&mut self, cx: &mut Context<Self>) {
        if self.view_menu_open || self.view_menu_sub.is_some() {
            self.view_menu_open = false;
            self.view_menu_sub = None;
            cx.notify();
        }
    }

    pub(crate) fn set_month_adjacent_events(
        &mut self,
        mode: MonthAdjacentEvents,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.month_adjacent_events != mode {
            self.prefs.month_adjacent_events = mode;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_month_past_events(&mut self, mode: MonthPastEvents, cx: &mut Context<Self>) {
        if self.prefs.month_past_events != mode {
            self.prefs.month_past_events = mode;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_month_items_per_day(&mut self, cap: u8, cx: &mut Context<Self>) {
        let clamped = if cap == 0 { 0 } else { cap.clamp(3, 10) };
        if self.prefs.month_items_per_day != clamped {
            self.prefs.month_items_per_day = clamped;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_month_sort_order(&mut self, order: MonthSortOrder, cx: &mut Context<Self>) {
        if self.prefs.month_sort_order != order {
            self.prefs.month_sort_order = order;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_month_title_two_lines(&mut self, two_lines: bool, cx: &mut Context<Self>) {
        if self.prefs.month_title_two_lines != two_lines {
            self.prefs.month_title_two_lines = two_lines;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_grid_scroll_step(&mut self, step: GridScrollStep, cx: &mut Context<Self>) {
        if self.prefs.grid_scroll_step != step {
            self.prefs.grid_scroll_step = step;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_grid_past_events(&mut self, mode: MonthPastEvents, cx: &mut Context<Self>) {
        if self.prefs.grid_past_events != mode {
            self.prefs.grid_past_events = mode;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    pub(crate) fn set_month_scroll_direction(
        &mut self,
        dir: MonthScrollDirection,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.month_scroll_direction != dir {
            self.prefs.month_scroll_direction = dir;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    /// 切换全视图事项卡片圆角风格（圆角 / 直角）。
    pub(crate) fn set_sharp_card_corners(&mut self, sharp: bool, cx: &mut Context<Self>) {
        if self.prefs.sharp_card_corners != sharp {
            self.prefs.sharp_card_corners = sharp;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    /// 切换日/网格视图事项卡片时间位置（顶部开始时刻 / 底部起止时间）。
    pub(crate) fn set_card_time_at_bottom(&mut self, at_bottom: bool, cx: &mut Context<Self>) {
        if self.prefs.card_time_at_bottom != at_bottom {
            self.prefs.card_time_at_bottom = at_bottom;
            self.store.save_prefs(&self.prefs);
            cx.notify();
        }
    }

    /// 开关未来 7 天小米天气（关闭时清空缓存并零网络活动，开启时立刻后台拉取）。
    pub(crate) fn set_weather_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.prefs.weather_enabled == enabled {
            return;
        }
        self.prefs.weather_enabled = enabled;
        self.store.save_prefs(&self.prefs);
        if enabled {
            self.refresh_weather_forecast(cx);
        } else {
            self.weather.clear();
        }
        cx.notify();
    }

    /// 异步拉取当前城市未来 7 天小米天气预报（不阻塞 UI 线程）。
    pub(crate) fn refresh_weather_forecast(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.weather_enabled {
            return;
        }
        let loc_key = self.prefs.weather_location_key.trim().to_string();
        if loc_key.is_empty() {
            return;
        }
        let lat = self.prefs.weather_lat.clone();
        let lon = self.prefs.weather_lon.clone();
        let locale = match self.prefs.lang {
            AppLang::Zh => "zh_cn",
            AppLang::Ja => "ja_jp",
        };
        let today = self.today;
        self.weather.fetch_gen = self.weather.fetch_gen.wrapping_add(1);
        let req_gen = self.weather.fetch_gen;
        self.weather.loading = true;
        self.weather.error = None;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let loc_key_bg = loc_key.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    fetch_xiaomi_forecast(&loc_key_bg, &lat, &lon, locale, today)
                })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if !this.prefs.weather_enabled || this.weather.fetch_gen != req_gen {
                    return;
                }
                this.weather.loading = false;
                match res {
                    Ok(days) => {
                        this.weather.forecast.clear();
                        for d in days {
                            this.weather.forecast.insert(d.date, d);
                        }
                        this.weather.fetched_location_key = Some(loc_key);
                        this.weather.last_fetched_at = Some(Instant::now());
                        this.weather.error = None;
                    }
                    Err(err) => {
                        this.weather.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn schedule_weather_city_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.weather.search_gen = self.weather.search_gen.wrapping_add(1);
        let req_gen = self.weather.search_gen;
        if query.is_empty() {
            self.weather.searching = false;
            self.weather.search_results.clear();
            cx.notify();
            return;
        }
        self.weather.searching = true;
        let locale = match self.prefs.lang {
            AppLang::Zh => "zh_cn",
            AppLang::Ja => "ja_jp",
        };
        cx.notify();

        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_millis(280))
                .await;
            let still_current = weak
                .update(cx, |this, _| this.weather.search_gen == req_gen)
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let res = cx
                .background_executor()
                .spawn(async move { fetch_xiaomi_cities(&query, locale) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.weather.search_gen != req_gen {
                    return;
                }
                this.weather.searching = false;
                if let Ok(list) = res {
                    this.weather.search_results = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn run_weather_city_search_now(&mut self, query: String, cx: &mut Context<Self>) {
        self.weather.search_gen = self.weather.search_gen.wrapping_add(1);
        let req_gen = self.weather.search_gen;
        if query.is_empty() {
            self.weather.searching = false;
            self.weather.search_results.clear();
            cx.notify();
            return;
        }
        self.weather.searching = true;
        let locale = match self.prefs.lang {
            AppLang::Zh => "zh_cn",
            AppLang::Ja => "ja_jp",
        };
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { fetch_xiaomi_cities(&query, locale) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.weather.search_gen != req_gen {
                    return;
                }
                this.weather.searching = false;
                if let Ok(list) = res {
                    this.weather.search_results = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_weather_city(
        &mut self,
        city: day0_core::weather::WeatherCity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.weather_city_name = city.name;
        self.prefs.weather_location_key = city.location_key;
        self.prefs.weather_lat = city.latitude;
        self.prefs.weather_lon = city.longitude;
        self.store.save_prefs(&self.prefs);
        self.weather.search_results.clear();
        self.weather.searching = false;
        self.weather_city_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.refresh_weather_forecast(cx);
        cx.notify();
    }

    pub(crate) fn start_google_oauth(&mut self, cx: &mut Context<Self>) {
        if self.google_sync.oauth_waiting {
            return;
        }
        let client_id = self.gcal_client_id_input.read(cx).value().trim().to_string();
        let client_secret = self
            .gcal_client_secret_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        self.google_cfg.client_id = client_id.clone();
        self.google_cfg.client_secret = client_secret.clone();
        self.store.save_google_config(&self.google_cfg);

        if client_id.is_empty() || client_secret.is_empty() {
            self.google_sync.error = Some(match self.prefs.lang {
                AppLang::Zh => "请填写 Client ID 与 Client Secret".to_string(),
                AppLang::Ja => "Client ID と Client Secret を入力してください".to_string(),
            });
            cx.notify();
            return;
        }

        self.google_sync.oauth_gen = self.google_sync.oauth_gen.wrapping_add(1);
        let req_gen = self.google_sync.oauth_gen;
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.google_sync.oauth_waiting = true;
        self.google_sync.error = None;
        self.google_sync.oauth_cancel_flag = Some(cancel.clone());
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { run_google_oauth_loopback(&client_id, &client_secret, cancel) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.google_sync.oauth_gen != req_gen {
                    return;
                }
                this.google_sync.oauth_waiting = false;
                this.google_sync.oauth_cancel_flag = None;
                match res {
                    Ok(auth) => {
                        this.google_cfg.enabled = true;
                        this.google_cfg.access_token = auth.access_token;
                        if let Some(rt) = auth.refresh_token {
                            if !rt.is_empty() {
                                this.google_cfg.refresh_token = rt;
                            }
                        }
                        this.google_cfg.token_expires_at = auth.expires_at;
                        this.google_cfg.account_email = auth.account_email;
                        if this.google_cfg.calendar_id.trim().is_empty() {
                            this.google_cfg.calendar_id = "primary".to_string();
                        }
                        this.store.save_google_config(&this.google_cfg);
                        this.google_sync.error = None;
                        this.sync_google_now(cx);
                    }
                    Err(e) => {
                        this.google_sync.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_google_oauth(&mut self, cx: &mut Context<Self>) {
        self.google_sync.oauth_gen = self.google_sync.oauth_gen.wrapping_add(1);
        if let Some(flag) = self.google_sync.oauth_cancel_flag.take() {
            flag.store(true, std::sync::atomic::Ordering::Release);
        }
        self.google_sync.oauth_waiting = false;
        cx.notify();
    }

    pub(crate) fn disconnect_google(&mut self, cx: &mut Context<Self>) {
        self.cancel_google_oauth(cx);
        self.google_sync.sync_gen = self.google_sync.sync_gen.wrapping_add(1);
        self.google_sync.account_gen = self.google_sync.account_gen.wrapping_add(1);
        self.google_sync.syncing = false;
        self.inflight_google_creates.clear();
        self.google_cfg.enabled = false;
        self.google_cfg.access_token.clear();
        self.google_cfg.refresh_token.clear();
        self.google_cfg.token_expires_at = 0;
        self.google_cfg.account_email.clear();
        self.store.save_google_config(&self.google_cfg);
        self.remove_events_by_source_prefix("gcal:");
        self.google_sync.error = None;
        self.google_sync.last_sync_summary = None;
        self.note_local_data_edit(cx);
        cx.notify();
    }

    pub(crate) fn sync_google_now(&mut self, cx: &mut Context<Self>) {
        if self.google_sync.syncing || !self.google_cfg.has_any_sync_source() {
            return;
        }
        self.google_sync.syncing = true;
        self.google_sync.error = None;
        self.google_sync.sync_gen = self.google_sync.sync_gen.wrapping_add(1);
        let req_gen = self.google_sync.sync_gen;
        let cfg = self.google_cfg.clone();
        let today = self.today;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { run_full_pull_sync(&cfg, today) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.google_sync.sync_gen != req_gen {
                    return;
                }
                this.google_sync.syncing = false;
                this.google_sync.last_synced_at = Some(Instant::now());
                this.apply_pull_sync_result(res);
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_pull_sync_result(&mut self, res: PullSyncResult) {
        let mut cfg_dirty = false;
        if let Some((tok, exp)) = res.updated_token {
            self.google_cfg.access_token = tok;
            self.google_cfg.token_expires_at = exp;
            cfg_dirty = true;
        }
        if let Some(rt) = res.updated_refresh_token {
            if !rt.is_empty() {
                self.google_cfg.refresh_token = rt;
                cfg_dirty = true;
            }
        }
        if cfg_dirty {
            self.store.save_google_config(&self.google_cfg);
        }
        let mut total = 0usize;
        if let Some(source) = res.gcal_source {
            if self.google_cfg.is_oauth_connected() {
                total += self.merge_external_source(
                    &source,
                    res.gcal_events,
                    res.gcal_complete,
                    Some(res.window_range),
                );
            }
        }
        for (source, events) in res.ics_results {
            let feed_still_on = source.strip_prefix("ics:").is_some_and(|fid| {
                self.google_cfg
                    .ics_feeds
                    .iter()
                    .any(|f| f.id == fid && f.enabled)
            });
            if feed_still_on {
                total += self.merge_external_source(&source, events, true, None);
            }
        }
        self.recent_pushed_ext_ids.clear();
        if res.errors.is_empty() {
            self.google_sync.error = None;
            self.google_sync.last_sync_summary = Some(match self.prefs.lang {
                AppLang::Zh => format!("已同步 {total} 条"),
                AppLang::Ja => format!("{total}件 同期済"),
            });
        } else {
            self.google_sync.error = Some(res.errors.join(" · "));
        }
    }

    fn remove_local_event_cleanup(&mut self, id: &str) {
        let _ = self.store.delete_event(id);
        self.events.retain(|e| e.id != id);
        self.bump_events_rev();
        let mut todos_touched = false;
        for todo in &mut self.todos {
            if todo.scheduled_event_id.as_deref() == Some(id) {
                todo.scheduled_event_id = None;
                let _ = self.store.upsert_todo(todo);
                todos_touched = true;
            }
        }
        if todos_touched {
            self.bump_todos_rev();
        }
        if self.agenda_peek.as_ref().is_some_and(|(pid, _)| pid == id) {
            self.agenda_peek = None;
        }
        if self.draft.as_ref().and_then(|d| d.id.as_deref()) == Some(id) {
            self.draft = None;
        }
        if self
            .focus_spotlight
            .as_ref()
            .is_some_and(|(sid, _, _)| sid == id)
        {
            self.focus_spotlight = None;
        }
    }

    fn merge_external_source(
        &mut self,
        source: &str,
        incoming: Vec<CalendarEvent>,
        allow_prune: bool,
        prune_window: Option<(NaiveDate, NaiveDate)>,
    ) -> usize {
        use std::collections::HashMap;
        let mut existing_by_ext: HashMap<String, CalendarEvent> = HashMap::new();
        for ev in &self.events {
            if ev.external_source.as_deref() == Some(source) {
                if let Some(eid) = ev.external_id.as_ref() {
                    existing_by_ext.insert(eid.clone(), ev.clone());
                }
            }
        }

        let mut seen_ext: HashSet<String> = HashSet::with_capacity(incoming.len());
        let mut to_upsert: Vec<CalendarEvent> = Vec::with_capacity(incoming.len());
        for mut inc in incoming {
            let Some(ext_id) = inc.external_id.clone() else {
                continue;
            };
            seen_ext.insert(ext_id.clone());
            if let Some(prev) = existing_by_ext.get(&ext_id) {
                inc.id = prev.id.clone();
                // 保留用户在 Day0 本地补充的视觉样式与行程准备时间
                inc.solid_accent = prev.solid_accent;
                inc.prep_mins = prev.prep_mins;
                inc.prep_kind = prev.prep_kind;
                inc.icon = prev.icon.clone();
                inc.secondary = prev.secondary;
                inc.todo_id = prev.todo_id.clone();
                inc.completed = prev.completed;
            }
            to_upsert.push(inc);
        }

        // 仅在拉取完整且落在时间窗内时，才清理远端已删除/取消的外部事件，并保护刚推送的新建事件
        let to_remove: Vec<String> = if allow_prune {
            self.events
                .iter()
                .filter(|ev| {
                    if ev.external_source.as_deref() != Some(source) {
                        return false;
                    }
                    if let Some((win_min, win_max)) = prune_window {
                        if !ev.recurrence.is_recurring()
                            && (ev.end_date.max(ev.start_date) < win_min || ev.start_date > win_max)
                        {
                            return false;
                        }
                    }
                    match ev.external_id.as_deref() {
                        None => true,
                        Some(eid) => {
                            !seen_ext.contains(eid) && !self.recent_pushed_ext_ids.contains(eid)
                        }
                    }
                })
                .map(|ev| ev.id.clone())
                .collect()
        } else {
            Vec::new()
        };

        let mut count = 0usize;
        if (!to_upsert.is_empty() || !to_remove.is_empty())
            && self.store.apply_event_batch(&to_upsert, &to_remove).is_ok()
        {
            count = to_upsert.len();
            for inc in to_upsert {
                self.apply_event_upsert_in_mem(inc);
            }
            if !to_remove.is_empty() {
                let remove_set: HashSet<&str> = to_remove.iter().map(String::as_str).collect();
                self.events.retain(|e| !remove_set.contains(e.id.as_str()));
                let mut todos_touched = false;
                for todo in &mut self.todos {
                    if todo
                        .scheduled_event_id
                        .as_deref()
                        .is_some_and(|id| remove_set.contains(id))
                    {
                        todo.scheduled_event_id = None;
                        let _ = self.store.upsert_todo(todo);
                        todos_touched = true;
                    }
                }
                if todos_touched {
                    self.bump_todos_rev();
                }
                if self
                    .agenda_peek
                    .as_ref()
                    .is_some_and(|(pid, _)| remove_set.contains(pid.as_str()))
                {
                    self.agenda_peek = None;
                }
                if self
                    .draft
                    .as_ref()
                    .and_then(|d| d.id.as_deref())
                    .is_some_and(|id| remove_set.contains(id))
                {
                    self.draft = None;
                }
                if self
                    .focus_spotlight
                    .as_ref()
                    .is_some_and(|(sid, _, _)| remove_set.contains(sid.as_str()))
                {
                    self.focus_spotlight = None;
                }
                self.bump_events_rev();
            }
        }

        count
    }

    fn remove_events_by_source_prefix(&mut self, prefix: &str) {
        let ids: Vec<String> = self
            .events
            .iter()
            .filter(|ev| {
                ev.external_source
                    .as_deref()
                    .is_some_and(|s| s.starts_with(prefix))
            })
            .map(|ev| ev.id.clone())
            .collect();
        for id in ids {
            self.remove_local_event_cleanup(&id);
        }
    }

    fn push_event_to_google_if_connected(&mut self, ev: CalendarEvent, cx: &mut Context<Self>) {
        // iCal 订阅事件为只读外部源，绝不回写到任何远端日历
        if ev
            .external_source
            .as_deref()
            .is_some_and(|s| s.starts_with("ics:"))
        {
            return;
        }
        let is_gcal = ev
            .external_source
            .as_deref()
            .is_some_and(|s| s.starts_with("gcal:"));
        let is_icloud = ev
            .external_source
            .as_deref()
            .is_some_and(|s| s.starts_with("icloud:"));

        let route_icloud = if is_icloud {
            self.icloud_cfg.is_connected()
        } else if is_gcal {
            false
        } else if self.icloud_cfg.is_connected() && !self.google_cfg.is_oauth_connected() {
            true
        } else if self.icloud_cfg.is_connected()
            && self.google_cfg.is_oauth_connected()
            && self.sync_provider_tab == 1
        {
            true
        } else {
            false
        };

        if route_icloud {
            self.push_event_to_icloud_bg(ev, cx);
            return;
        }
        if !self.google_cfg.is_oauth_connected() {
            return;
        }
        let is_create_post = !(is_gcal
            && ev
                .external_id
                .as_deref()
                .is_some_and(|s| !s.is_empty()));
        let local_id = ev.id.clone();
        let mut create_token: Option<u64> = None;
        if is_create_post {
            if self.inflight_google_creates.contains_key(&local_id) {
                return;
            }
            self.inflight_google_create_seq = self.inflight_google_create_seq.wrapping_add(1);
            let tok = self.inflight_google_create_seq;
            self.inflight_google_creates.insert(local_id.clone(), tok);
            create_token = Some(tok);
        }
        let sent_payload = is_create_post.then(|| event_to_gcal_payload(&ev).to_string());
        let ev_tombstone = is_create_post.then(|| ev.clone());
        let account_gen = self.google_sync.account_gen;
        let backup_gen = self.backup_runtime.backup_gen;
        let cfg = self.google_cfg.clone();
        let cal_id = if cfg.calendar_id.trim().is_empty() {
            "primary".to_string()
        } else {
            cfg.calendar_id.clone()
        };
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { push_gcal_upsert(&cfg, &ev) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(tok) = create_token {
                    if this.inflight_google_creates.get(&local_id).copied() == Some(tok) {
                        this.inflight_google_creates.remove(&local_id);
                    }
                }
                if !this.google_cfg.is_oauth_connected()
                    || this.google_sync.account_gen != account_gen
                    || this.backup_runtime.backup_gen != backup_gen
                {
                    return;
                }
                match res {
                    Ok((remote_id, refreshed)) => {
                        if let Some((tok, exp)) = refreshed {
                            this.google_cfg.access_token = tok;
                            this.google_cfg.token_expires_at = exp;
                            this.store.save_google_config(&this.google_cfg);
                        }
                        let src = format!("gcal:{cal_id}");
                        this.recent_pushed_ext_ids.insert(remote_id.clone());
                        let mut followup_update: Option<CalendarEvent> = None;
                        let mut deleted_while_inflight = false;
                        let mut ext_updated = false;
                        if let Some(slot) = this.events.iter_mut().find(|e| e.id == local_id) {
                            if slot.external_id.as_deref() != Some(remote_id.as_str())
                                || slot.external_source.as_deref() != Some(src.as_str())
                            {
                                slot.external_source = Some(src.clone());
                                slot.external_id = Some(remote_id.clone());
                                let _ = this.store.upsert_event(slot);
                                ext_updated = true;
                            }
                            if let Some(ref sent) = sent_payload {
                                if event_to_gcal_payload(slot).to_string() != *sent {
                                    followup_update = Some(slot.clone());
                                }
                            }
                        } else if is_create_post {
                            deleted_while_inflight = true;
                        }
                        if ext_updated {
                            this.bump_events_rev();
                        }
                        this.google_sync.error = None;
                        if let Some(updated_ev) = followup_update {
                            this.push_event_to_google_if_connected(updated_ev, cx);
                        } else if deleted_while_inflight {
                            if let Some(mut tombstone) = ev_tombstone {
                                tombstone.external_source = Some(src);
                                tombstone.external_id = Some(remote_id);
                                this.delete_event_from_google_if_connected(&tombstone, cx);
                            }
                        }
                    }
                    Err(e) => {
                        this.google_sync.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn push_event_to_icloud_bg(&mut self, ev: CalendarEvent, cx: &mut Context<Self>) {
        if !self.icloud_cfg.is_connected() {
            return;
        }
        let account_gen = self.icloud_sync.account_gen;
        let backup_gen = self.backup_runtime.backup_gen;
        let cfg = self.icloud_cfg.clone();
        let local_id = ev.id.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { push_icloud_upsert(&cfg, &ev) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if !this.icloud_cfg.is_connected()
                    || this.icloud_sync.account_gen != account_gen
                    || this.backup_runtime.backup_gen != backup_gen
                {
                    return;
                }
                match res {
                    Ok((src, resource_href)) => {
                        this.recent_pushed_ext_ids.insert(resource_href.clone());
                        if let Some(slot) = this.events.iter_mut().find(|e| e.id == local_id) {
                            if slot.external_id.as_deref() != Some(resource_href.as_str())
                                || slot.external_source.as_deref() != Some(src.as_str())
                            {
                                slot.external_source = Some(src);
                                slot.external_id = Some(resource_href);
                                let _ = this.store.upsert_event(slot);
                                this.bump_events_rev();
                            }
                        }
                        this.icloud_sync.error = None;
                    }
                    Err(e) => {
                        this.icloud_sync.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_event_from_google_if_connected(&mut self, ev: &CalendarEvent, cx: &mut Context<Self>) {
        if ev
            .external_source
            .as_deref()
            .is_some_and(|s| s.starts_with("icloud:"))
        {
            if !self.icloud_cfg.is_connected() {
                return;
            }
            let Some(res_href) = ev.external_id.clone().filter(|s| !s.is_empty()) else {
                return;
            };
            let account_gen = self.icloud_sync.account_gen;
            let backup_gen = self.backup_runtime.backup_gen;
            let cfg = self.icloud_cfg.clone();
            cx.spawn(async move |weak, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { push_icloud_delete(&cfg, &res_href) })
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    if !this.icloud_cfg.is_connected()
                        || this.icloud_sync.account_gen != account_gen
                        || this.backup_runtime.backup_gen != backup_gen
                    {
                        return;
                    }
                    if let Err(e) = res {
                        this.icloud_sync.error = Some(e);
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        if !self.google_cfg.is_oauth_connected() {
            return;
        }
        if !ev
            .external_source
            .as_deref()
            .is_some_and(|s| s.starts_with("gcal:"))
        {
            return;
        }
        let Some(remote_id) = ev.external_id.clone().filter(|s| !s.is_empty()) else {
            return;
        };
        let account_gen = self.google_sync.account_gen;
        let backup_gen = self.backup_runtime.backup_gen;
        let cfg = self.google_cfg.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { push_gcal_delete(&cfg, &remote_id) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if !this.google_cfg.is_oauth_connected()
                    || this.google_sync.account_gen != account_gen
                    || this.backup_runtime.backup_gen != backup_gen
                {
                    return;
                }
                match res {
                    Ok(refreshed) => {
                        if let Some((tok, exp)) = refreshed {
                            this.google_cfg.access_token = tok;
                            this.google_cfg.token_expires_at = exp;
                            this.store.save_google_config(&this.google_cfg);
                        }
                    }
                    Err(e) => {
                        this.google_sync.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_sync_provider_tab(&mut self, tab: u8, cx: &mut Context<Self>) {
        self.sync_provider_tab = tab.min(1);
        cx.notify();
    }

    pub(crate) fn connect_icloud(&mut self, cx: &mut Context<Self>) {
        if self.icloud_sync.connecting {
            return;
        }
        let apple_id = self.icloud_apple_id_input.read(cx).value().trim().to_string();
        let app_password = self
            .icloud_app_password_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        self.icloud_cfg.apple_id = apple_id.clone();
        self.icloud_cfg.app_password = app_password.clone();
        self.store.save_icloud_config(&self.icloud_cfg);

        if apple_id.is_empty() || app_password.is_empty() {
            self.icloud_sync.error = Some(match self.prefs.lang {
                AppLang::Zh => "请填写 Apple ID 与 App 专用密码".to_string(),
                AppLang::Ja => "Apple ID と App 用パスワードを入力してください".to_string(),
            });
            cx.notify();
            return;
        }

        self.icloud_sync.connecting = true;
        self.icloud_sync.error = None;
        self.icloud_connect_gen = self.icloud_connect_gen.wrapping_add(1);
        let conn_gen = self.icloud_connect_gen;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { connect_and_discover_icloud(&apple_id, &app_password) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.icloud_connect_gen != conn_gen {
                    return;
                }
                this.icloud_sync.connecting = false;
                match res {
                    Ok(cfg) => {
                        this.icloud_cfg = cfg;
                        this.store.save_icloud_config(&this.icloud_cfg);
                        this.icloud_sync.error = None;
                        this.sync_icloud_now(cx);
                    }
                    Err(e) => {
                        this.icloud_sync.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn disconnect_icloud(&mut self, cx: &mut Context<Self>) {
        self.icloud_connect_gen = self.icloud_connect_gen.wrapping_add(1);
        self.icloud_sync.sync_gen = self.icloud_sync.sync_gen.wrapping_add(1);
        self.icloud_sync.account_gen = self.icloud_sync.account_gen.wrapping_add(1);
        self.icloud_cfg.enabled = false;
        self.icloud_cfg.app_password.clear();
        self.icloud_cfg.principal_href.clear();
        self.icloud_cfg.calendar_home_href.clear();
        self.icloud_cfg.default_write_href.clear();
        self.icloud_cfg.calendars.clear();
        self.store.save_icloud_config(&self.icloud_cfg);
        self.remove_events_by_source_prefix("icloud:");
        self.icloud_sync.connecting = false;
        self.icloud_sync.syncing = false;
        self.icloud_sync.error = None;
        self.icloud_sync.last_sync_summary = None;
        self.note_local_data_edit(cx);
        cx.notify();
    }

    pub(crate) fn sync_icloud_now(&mut self, cx: &mut Context<Self>) {
        if self.icloud_sync.syncing || !self.icloud_cfg.has_enabled_calendars() {
            return;
        }
        self.icloud_sync.syncing = true;
        self.icloud_sync.error = None;
        self.icloud_sync.sync_gen = self.icloud_sync.sync_gen.wrapping_add(1);
        let req_gen = self.icloud_sync.sync_gen;
        let cfg = self.icloud_cfg.clone();
        let today = self.today;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { pull_icloud_calendars(&cfg, today) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.icloud_sync.sync_gen != req_gen {
                    return;
                }
                this.icloud_sync.syncing = false;
                this.icloud_sync.last_synced_at = Some(Instant::now());
                this.apply_icloud_pull_result(res);
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_icloud_pull_result(&mut self, res: ICloudPullResult) {
        let mut total = 0usize;
        for (source, events) in res.calendar_results {
            let cal_still_on = self.icloud_cfg.is_connected()
                && source.strip_prefix("icloud:").is_some_and(|href| {
                    self.icloud_cfg
                        .calendars
                        .iter()
                        .any(|c| c.href == href && c.enabled)
                });
            if cal_still_on {
                total += self.merge_external_source(
                    &source,
                    events,
                    true,
                    Some(res.window_range),
                );
            }
        }
        self.recent_pushed_ext_ids.clear();
        if res.errors.is_empty() {
            self.icloud_sync.error = None;
            self.icloud_sync.last_sync_summary = Some(match self.prefs.lang {
                AppLang::Zh => format!("已同步 {total} 条"),
                AppLang::Ja => format!("{total}件 同期済"),
            });
        } else {
            self.icloud_sync.error = Some(res.errors.join(" · "));
        }
    }

    pub(crate) fn toggle_icloud_calendar(&mut self, cal_href: &str, cx: &mut Context<Self>) {
        let Some(c) = self
            .icloud_cfg
            .calendars
            .iter_mut()
            .find(|c| c.href == cal_href)
        else {
            return;
        };
        c.enabled = !c.enabled;
        let enabled_now = c.enabled;
        self.store.save_icloud_config(&self.icloud_cfg);
        self.icloud_sync.sync_gen = self.icloud_sync.sync_gen.wrapping_add(1);
        self.icloud_sync.syncing = false;
        if enabled_now {
            self.sync_icloud_now(cx);
        } else {
            self.remove_events_by_source_prefix(&format!("icloud:{cal_href}"));
        }
        self.note_local_data_edit(cx);
        cx.notify();
    }

    pub(crate) fn cycle_icloud_calendar_color(&mut self, cal_href: &str, cx: &mut Context<Self>) {
        let Some(c) = self
            .icloud_cfg
            .calendars
            .iter_mut()
            .find(|c| c.href == cal_href)
        else {
            return;
        };
        let idx = CalendarColor::ALL
            .iter()
            .position(|&col| col == c.color)
            .unwrap_or(0);
        c.color = CalendarColor::ALL[(idx + 1) % CalendarColor::ALL.len()];
        let next_color = c.color;
        self.store.save_icloud_config(&self.icloud_cfg);
        let source = format!("icloud:{cal_href}");
        let mut updated = Vec::new();
        for ev in &mut self.events {
            if ev.external_source.as_deref() == Some(source.as_str()) {
                ev.color = next_color;
                updated.push(ev.clone());
            }
        }
        if !updated.is_empty() {
            let _ = self.store.apply_event_batch(&updated, &[]);
            self.bump_events_rev();
            self.note_local_data_edit(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_icloud_default_write_calendar(
        &mut self,
        cal_href: &str,
        cx: &mut Context<Self>,
    ) {
        self.icloud_cfg.default_write_href = cal_href.to_string();
        if let Some(c) = self
            .icloud_cfg
            .calendars
            .iter_mut()
            .find(|c| c.href == cal_href)
        {
            c.enabled = true;
        }
        self.store.save_icloud_config(&self.icloud_cfg);
        cx.notify();
    }

    pub(crate) fn add_ics_feed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.ics_url_input.read(cx).value().trim().to_string();
        if url.is_empty() {
            return;
        }
        if !(url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("webcal://"))
        {
            self.google_sync.error = Some(match self.prefs.lang {
                AppLang::Zh => "请输入 https:// 或 webcal:// 订阅链接".to_string(),
                AppLang::Ja => "https:// または webcal:// の URL を入力してください".to_string(),
            });
            cx.notify();
            return;
        }
        let raw_name = self.ics_name_input.read(cx).value().trim().to_string();
        let name = if raw_name.is_empty() {
            format!("Google {}", self.google_cfg.ics_feeds.len() + 1)
        } else {
            raw_name
        };
        let color = CalendarColor::ALL
            [(self.google_cfg.ics_feeds.len() + 2) % CalendarColor::ALL.len()];
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.google_cfg.ics_feeds.push(IcsFeedConfig {
            id,
            name,
            url,
            color,
            enabled: true,
        });
        self.store.save_google_config(&self.google_cfg);
        self.ics_name_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.ics_url_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.google_sync.error = None;
        self.sync_google_now(cx);
        cx.notify();
    }

    pub(crate) fn toggle_ics_feed(&mut self, feed_id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.google_cfg.ics_feeds.iter_mut().find(|f| f.id == feed_id) else {
            return;
        };
        f.enabled = !f.enabled;
        let enabled_now = f.enabled;
        self.store.save_google_config(&self.google_cfg);
        self.google_sync.sync_gen = self.google_sync.sync_gen.wrapping_add(1);
        self.google_sync.syncing = false;
        if enabled_now {
            self.sync_google_now(cx);
        } else {
            self.remove_events_by_source_prefix(&format!("ics:{feed_id}"));
        }
        self.note_local_data_edit(cx);
        cx.notify();
    }

    pub(crate) fn cycle_ics_feed_color(&mut self, feed_id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.google_cfg.ics_feeds.iter_mut().find(|f| f.id == feed_id) else {
            return;
        };
        let idx = CalendarColor::ALL
            .iter()
            .position(|&c| c == f.color)
            .unwrap_or(0);
        f.color = CalendarColor::ALL[(idx + 1) % CalendarColor::ALL.len()];
        let next_color = f.color;
        self.store.save_google_config(&self.google_cfg);
        let source = format!("ics:{feed_id}");
        let mut updated = Vec::new();
        for ev in &mut self.events {
            if ev.external_source.as_deref() == Some(source.as_str()) {
                ev.color = next_color;
                updated.push(ev.clone());
            }
        }
        if !updated.is_empty() {
            let _ = self.store.apply_event_batch(&updated, &[]);
            self.bump_events_rev();
            self.note_local_data_edit(cx);
        }
        cx.notify();
    }

    pub(crate) fn remove_ics_feed(&mut self, feed_id: &str, cx: &mut Context<Self>) {
        self.google_sync.sync_gen = self.google_sync.sync_gen.wrapping_add(1);
        self.google_sync.syncing = false;
        self.google_cfg.ics_feeds.retain(|f| f.id != feed_id);
        self.store.save_google_config(&self.google_cfg);
        self.remove_events_by_source_prefix(&format!("ics:{feed_id}"));
        self.note_local_data_edit(cx);
        cx.notify();
    }

    pub(crate) fn export_calendar_ics(&mut self, cx: &mut Context<Self>) {
        match export_calendar_to_ics_file(&self.events) {
            Ok(_) => {
                self.google_sync.error = None;
                self.flash_hint(UiText::of(self.prefs.lang).hint_ics_exported, cx);
            }
            Err(e) => {
                self.google_sync.error = Some(e);
            }
        }
        cx.notify();
    }

    // ───────────────────────── 现代化备份：本地自动轮转 + 导入导出 + 自托管服务器 ─────────────────────────

    pub(crate) fn active_backups_dir(&self) -> std::path::PathBuf {
        resolve_backups_dir_for_db(self.store.db_path(), &self.backup_cfg.local_dir)
    }

    fn sync_ui_after_prefs_reload(
        &mut self,
        prev_lang: AppLang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        apply_window_surface(self.prefs.dark_mode, self.prefs.ui_theme, window, cx);
        self.rendered_hour_h = self.prefs.hour_height;
        let restored_h = self.prefs.hour_height;
        self.zoom_slider
            .update(cx, |s, cx| s.set_value(restored_h, window, cx));
        self.density_slider
            .update(cx, |s, cx| s.set_value(restored_h, window, cx));
        let restored_end_h = self.prefs.clamped_day_end_hour() as f32;
        self.day_end_slider
            .update(cx, |s, cx| s.set_value(restored_end_h, window, cx));

        if self.prefs.lang != prev_lang {
            let txt = UiText::of(self.prefs.lang);
            self.todo_input
                .update(cx, |s, cx| s.set_placeholder(txt.todo_placeholder, window, cx));
            self.draft_title_input
                .update(cx, |s, cx| s.set_placeholder(txt.title_placeholder, window, cx));
            self.draft_notes_input
                .update(cx, |s, cx| s.set_placeholder(txt.notes_placeholder, window, cx));
            self.nl_input
                .update(cx, |s, cx| s.set_placeholder(txt.nl_pill_placeholder, window, cx));
            self.weather_city_input.update(cx, |s, cx| {
                s.set_placeholder(txt.pref_weather_city_placeholder, window, cx)
            });
            self.ics_name_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_ics_name_placeholder, window, cx)
            });
            self.ics_url_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_ics_url_placeholder, window, cx)
            });
            self.icloud_apple_id_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_apple_id, window, cx)
            });
            self.icloud_app_password_input.update(cx, |s, cx| {
                s.set_placeholder(txt.sync_app_password, window, cx)
            });
            self.backup_server_url_input.update(cx, |s, cx| {
                s.set_placeholder(txt.backup_server_url_placeholder, window, cx)
            });
            self.backup_server_token_input.update(cx, |s, cx| {
                s.set_placeholder(txt.backup_server_token_placeholder, window, cx)
            });
        }

        if self.prefs.screen_time_enabled {
            self.screen_time
                .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
        } else {
            self.screen_time.disconnect_and_clear();
        }
    }

    fn clear_transient_interaction_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drag = None;
        self.liquid_pill.trigger_retract();
        self.editing_todo_id = None;
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        self.day_marker = None;
        self.day_marker_last = None;
        self.focus_spotlight = None;
        if self.nl_mode != NlMode::Idle {
            self.reset_nl_composer_state(window, cx);
        }
    }

    pub(crate) fn choose_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backup_runtime.dialog_open {
            return;
        }
        if env_data_dir_override().is_some() {
            self.backup_runtime.error =
                Some("当前由环境变量 DAY0_DATA_DIR 指定，无法在界面修改".to_string());
            cx.notify();
            return;
        }
        self.backup_runtime.dialog_open = true;
        let cur_dir = self
            .store
            .db_path()
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(default_data_dir);
        let title = UiText::of(self.prefs.lang).pref_change_folder.to_string();
        self.backup_runtime.error = None;

        cx.spawn_in(window, async move |weak, cx| {
            let chosen = cx
                .background_executor()
                .spawn(async move { pick_folder_path(&title, Some(&cur_dir)) })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.backup_runtime.dialog_open = false;
                if let Some(target_dir) = chosen {
                    this.apply_data_folder_change(target_dir, true, window, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn reset_data_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if env_data_dir_override().is_some() {
            self.backup_runtime.error =
                Some("当前由环境变量 DAY0_DATA_DIR 指定，无法恢复默认".to_string());
            cx.notify();
            return;
        }
        let target_dir = default_data_dir();
        self.apply_data_folder_change(target_dir, false, window, cx);
    }

    fn apply_data_folder_change(
        &mut self,
        target_dir: std::path::PathBuf,
        set_custom: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_backup_server_inputs(cx);
        let cur_dir = self
            .store
            .db_path()
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(default_data_dir);
        let same_dir = match (
            std::fs::canonicalize(&cur_dir),
            std::fs::canonicalize(&target_dir),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => cur_dir == target_dir,
        };
        if same_dir {
            if !set_custom {
                let _ = set_custom_data_dir(None);
                cx.notify();
            }
            return;
        }

        if let Err(e) = verify_dir_writable(&target_dir) {
            self.backup_runtime.error = Some(e);
            cx.notify();
            return;
        }

        let target_db = target_dir.join("day0.db");
        let existed = target_db.is_file();
        if !existed {
            if let Err(e) = self.store.export_sqlite_snapshot(&target_db) {
                self.backup_runtime.error = Some(e);
                cx.notify();
                return;
            }
        }

        let new_store = match Day0Store::open_at(&target_db) {
            Ok(s) => s,
            Err(e) => {
                self.backup_runtime.error = Some(e);
                cx.notify();
                return;
            }
        };

        let ptr_res = if set_custom {
            set_custom_data_dir(Some(&target_dir))
        } else {
            set_custom_data_dir(None)
        };
        if let Err(e) = ptr_res {
            self.backup_runtime.error = Some(e);
            cx.notify();
            return;
        }

        // 作废旧库上的在途备份与外部推送回调，避免回写污染新库
        self.backup_runtime.backup_gen = self.backup_runtime.backup_gen.wrapping_add(1);
        self.backup_runtime.busy = false;
        self.inflight_google_creates.clear();
        self.store = new_store;

        if existed {
            self.google_sync.oauth_gen = self.google_sync.oauth_gen.wrapping_add(1);
            if let Some(flag) = self.google_sync.oauth_cancel_flag.take() {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
            self.google_sync.oauth_waiting = false;
            self.google_sync.sync_gen = self.google_sync.sync_gen.wrapping_add(1);
            self.google_sync.account_gen = self.google_sync.account_gen.wrapping_add(1);
            self.google_sync.syncing = false;
            self.recent_pushed_ext_ids.clear();
            self.icloud_connect_gen = self.icloud_connect_gen.wrapping_add(1);
            self.icloud_sync.connecting = false;
            self.icloud_sync.sync_gen = self.icloud_sync.sync_gen.wrapping_add(1);
            self.icloud_sync.account_gen = self.icloud_sync.account_gen.wrapping_add(1);
            self.icloud_sync.syncing = false;
            let prev_lang = self.prefs.lang;
            self.events = self.store.load_events();
            self.todos = self.store.load_todos();
            self.bump_events_rev();
            self.bump_todos_rev();
            self.last_backup_data_rev = self.data_rev();
            let mut next_prefs = self.store.load_prefs();
            if !next_prefs.screen_time_enabled {
                if next_prefs.view_mode == ViewMode::ScreenTime {
                    next_prefs.view_mode = ViewMode::Grid;
                }
                next_prefs.grid_compare_screen_time = false;
            }
            self.prefs = next_prefs;
            self.google_cfg = self.store.load_google_config();
            self.icloud_cfg = self.store.load_icloud_config();
            self.backup_cfg = self.store.load_backup_config();

            self.sync_ui_after_prefs_reload(prev_lang, window, cx);
            let g_id = self.google_cfg.client_id.clone();
            let g_sec = self.google_cfg.client_secret.clone();
            let ic_id = self.icloud_cfg.apple_id.clone();
            let ic_pw = self.icloud_cfg.app_password.clone();
            let bk_url = self.backup_cfg.server_url.clone();
            let bk_tok = self.backup_cfg.server_token.clone();
            self.gcal_client_id_input
                .update(cx, |s, cx| s.set_value(g_id, window, cx));
            self.gcal_client_secret_input
                .update(cx, |s, cx| s.set_value(g_sec, window, cx));
            self.icloud_apple_id_input
                .update(cx, |s, cx| s.set_value(ic_id, window, cx));
            self.icloud_app_password_input
                .update(cx, |s, cx| s.set_value(ic_pw, window, cx));
            self.backup_server_url_input
                .update(cx, |s, cx| s.set_value(bk_url, window, cx));
            self.backup_server_token_input
                .update(cx, |s, cx| s.set_value(bk_tok, window, cx));

            self.history = HistoryStack::new();
            self.draft = None;
            self.draft_last = None;
            self.day_peek = None;
            self.day_peek_last = None;
            self.agenda_peek = None;
            self.clear_transient_interaction_state(window, cx);
            self.year_index_cache.borrow_mut().take();
        }

        let bdir = self.active_backups_dir();
        self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
        self.backup_runtime.last_fingerprint = compute_data_fingerprint(&self.events, &self.todos);
        self.backup_runtime.pending_restore = None;
        self.backup_runtime.pending_conflict = None;
        self.backup_runtime.pending_post_edit_sync = false;
        self.backup_runtime.last_local_attempt_ts = 0;
        self.backup_runtime.error = None;
        self.backup_runtime.status_msg = None;

        let txt = UiText::of(self.prefs.lang);
        self.flash_hint(
            if existed {
                txt.hint_data_dir_switched
            } else {
                txt.hint_data_dir_migrated
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn choose_backup_folder(&mut self, cx: &mut Context<Self>) {
        if self.backup_runtime.dialog_open {
            return;
        }
        self.backup_runtime.dialog_open = true;
        let cur_dir = self.active_backups_dir();
        let title = UiText::of(self.prefs.lang).pref_change_folder.to_string();
        self.backup_runtime.error = None;

        cx.spawn(async move |weak, cx| {
            let chosen = cx
                .background_executor()
                .spawn(async move { pick_folder_path(&title, Some(&cur_dir)) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.backup_runtime.dialog_open = false;
                if let Some(dir) = chosen {
                    if let Err(e) = verify_dir_writable(&dir) {
                        this.backup_runtime.error = Some(e);
                    } else {
                        this.backup_cfg.local_dir = dir.to_string_lossy().to_string();
                        this.store.save_backup_config(&this.backup_cfg);
                        this.backup_runtime.local_snapshots = list_local_backup_snapshots(&dir);
                        this.backup_runtime.last_local_attempt_ts = 0;
                        this.backup_runtime.error = None;
                        this.flash_hint(UiText::of(this.prefs.lang).hint_backup_dir_changed, cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn reset_backup_folder(&mut self, cx: &mut Context<Self>) {
        if !self.backup_cfg.local_dir.is_empty() {
            self.backup_cfg.local_dir.clear();
            self.store.save_backup_config(&self.backup_cfg);
            let dir = self.active_backups_dir();
            self.backup_runtime.local_snapshots = list_local_backup_snapshots(&dir);
            self.backup_runtime.last_local_attempt_ts = 0;
            self.backup_runtime.error = None;
            self.flash_hint(UiText::of(self.prefs.lang).hint_backup_dir_changed, cx);
            cx.notify();
        }
    }

    pub(crate) fn open_backup_folder(&mut self, cx: &mut Context<Self>) {
        let dir = self.active_backups_dir();
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer.exe")
                .arg(dir.as_os_str())
                .spawn();
        }
        self.flash_hint(UiText::of(self.prefs.lang).hint_opened_data, cx);
    }

    fn sync_backup_server_inputs(&mut self, cx: &Context<Self>) {
        let prev_normalized_url = self.backup_cfg.normalized_server_url();
        let url = self.backup_server_url_input.read(cx).value().trim().to_string();
        let token = self.backup_server_token_input.read(cx).value().trim().to_string();
        if self.backup_cfg.server_url != url || self.backup_cfg.server_token != token {
            self.backup_cfg.server_url = url;
            self.backup_cfg.server_token = token;
            if self.backup_cfg.normalized_server_url() != prev_normalized_url {
                self.backup_cfg.last_remote_rev = 0;
                self.backup_cfg.last_synced_fingerprint.clear();
                self.backup_cfg.last_screen_time_checksum.clear();
                self.backup_runtime.pending_conflict = None;
                self.store.clear_sync_base();
            }
            self.store.save_backup_config(&self.backup_cfg);
        }
    }

    fn load_valid_sync_base(&self) -> Option<SyncBaseSnapshot> {
        let rev = self.backup_cfg.last_remote_rev;
        if rev == 0 {
            return None;
        }
        self.store.load_sync_base().filter(|b| b.rev == rev)
    }

    fn persist_current_sync_base(&self, rev: u64) {
        if rev > 0 {
            self.store.save_sync_base(&SyncBaseSnapshot {
                rev,
                events: self.events.clone(),
                todos: self.todos.clone(),
            });
        } else {
            self.store.clear_sync_base();
        }
    }

    pub(crate) fn refresh_pending_conflict_diff(&mut self) -> bool {
        let live_base = self.load_valid_sync_base();
        let events = &self.events;
        let todos = &self.todos;
        let local_edit_ts = self.backup_cfg.last_local_edit_ts;
        let last_remote_rev = self.backup_cfg.last_remote_rev;
        if let Some(conflict) = self.backup_runtime.pending_conflict.as_mut() {
            let live_diff = compute_sync_diff(
                live_base.as_ref(),
                events,
                todos,
                local_edit_ts,
                &conflict.envelope,
                conflict.remote_rev,
                last_remote_rev,
            );
            conflict.refresh_diff(live_diff)
        } else {
            false
        }
    }

    fn maybe_flush_pending_post_edit_sync(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.backup_runtime.busy
            && self.drag.is_none()
            && std::mem::take(&mut self.backup_runtime.pending_post_edit_sync)
            && self.backup_runtime.pending_conflict.is_none()
            && self.backup_cfg.has_valid_server()
        {
            self.check_server_sync_freshness(true, window, cx);
        }
    }

    /// 记录用户本地增删改时间戳，并在配置了有效备份服务器时防抖 4 秒触发静默同步。
    pub(crate) fn note_local_data_edit(&mut self, cx: &mut Context<Self>) {
        self.backup_cfg.last_local_edit_ts = chrono::Utc::now().timestamp();
        self.store.save_backup_config(&self.backup_cfg);
        if !self.backup_cfg.has_valid_server() || self.backup_runtime.pending_conflict.is_some() {
            return;
        }
        self.backup_runtime.edit_sync_gen = self.backup_runtime.edit_sync_gen.wrapping_add(1);
        let sync_gen = self.backup_runtime.edit_sync_gen;
        let win_handle = self.main_window_handle;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(StdDuration::from_secs(4))
                .await;
            let _ = win_handle.update(cx, |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.backup_runtime.edit_sync_gen == sync_gen {
                        if this.backup_runtime.busy {
                            this.backup_runtime.pending_post_edit_sync = true;
                        } else {
                            this.check_server_sync_freshness(true, window, cx);
                        }
                    }
                });
            });
        })
        .detach();
    }

    /// 轻量检查自托管云端修订新鲜度（解耦于本地 1h/24h 备份周期，默认带 15 秒冷却）。
    pub(crate) fn check_server_sync_freshness(
        &mut self,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_backup_server_inputs(cx);
        if !self.backup_cfg.has_valid_server()
            || self.backup_runtime.busy
            || self.backup_runtime.dialog_open
            || self.backup_runtime.pending_restore.is_some()
            || self.backup_runtime.pending_conflict.is_some()
        {
            return;
        }
        if self.drag.is_some() {
            self.backup_runtime.pending_post_edit_sync = true;
            return;
        }
        let now_ts = chrono::Utc::now().timestamp();
        if !force && now_ts - self.backup_runtime.last_freshness_check_ts < 15 {
            return;
        }
        self.backup_runtime.last_freshness_check_ts = now_ts;
        self.backup_runtime.busy = true;
        let req_gen = self.backup_runtime.backup_gen;
        let events = self.events.clone();
        let todos = self.todos.clone();
        let prefs = self.prefs.clone();
        let cfg = self.backup_cfg.clone();
        let sync_base = self.load_valid_sync_base();
        let fp = compute_data_fingerprint(&events, &todos);
        let local_fp_hex = format!("{fp:016x}");
        let local_empty = events.is_empty() && todos.is_empty();

        cx.spawn_in(window, async move |weak, cx| {
            let local_fp_bg = local_fp_hex.clone();
            let (done_ts, remote) = cx
                .background_executor()
                .spawn(async move {
                    let st_opt = if prefs.screen_time_enabled {
                        build_desktop_screen_time_snapshot(
                            prefs.clipflow_data_dir.as_deref(),
                            prefs.lang,
                            &cfg.device_name,
                        )
                    } else {
                        None
                    };
                    let outcome = execute_remote_3way_sync(
                        &cfg,
                        &events,
                        &todos,
                        &prefs,
                        sync_base.as_ref(),
                        None,
                        &local_fp_bg,
                        local_empty,
                        st_opt,
                    );
                    (chrono::Utc::now().timestamp(), outcome)
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                this.backup_runtime.busy = false;
                this.backup_runtime.last_freshness_check_ts = done_ts;
                this.handle_remote_backup_outcome(
                    remote,
                    done_ts,
                    &local_fp_hex,
                    false,
                    true,
                    window,
                    cx,
                );
                this.maybe_flush_pending_post_edit_sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn merge_screen_time_for_sync(
        &self,
        local_st: Option<(ScreenTimeSyncSnapshot, String)>,
        remote_st: Option<&ScreenTimeSyncSnapshot>,
    ) -> Option<(ScreenTimeSyncSnapshot, String)> {
        let local_eff = local_st.or_else(|| self.store.load_screen_time_snapshot());
        match (local_eff, remote_st) {
            (Some((lst, _)), Some(rst)) => {
                let merged = merge_screen_time_snapshots(&lst, rst);
                compute_screen_time_checksum(&merged)
                    .ok()
                    .map(|cs| (merged, cs))
            }
            (Some(pair), None) => Some(pair),
            (None, Some(rst)) => compute_screen_time_checksum(rst)
                .ok()
                .map(|cs| (rst.clone(), cs)),
            (None, None) => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_auto_merge_and_push(
        &mut self,
        remote_rev: u64,
        envelope: BackupEnvelope,
        diff: SyncDiffReport,
        local_st: Option<(ScreenTimeSyncSnapshot, String)>,
        local_fp_hex: &str,
        is_manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !is_manual && self.drag.is_some() {
            self.backup_runtime.pending_post_edit_sync = true;
            return;
        }
        let live_base = self.load_valid_sync_base();
        let cur_fp = compute_data_fingerprint(&self.events, &self.todos);
        let cur_fp_hex = format!("{cur_fp:016x}");
        let effective_diff = if cur_fp_hex != local_fp_hex {
            let re_diff = compute_sync_diff(
                live_base.as_ref(),
                &self.events,
                &self.todos,
                self.backup_cfg.last_local_edit_ts,
                &envelope,
                remote_rev,
                self.backup_cfg.last_remote_rev,
            );
            if !re_diff.can_auto_merge {
                self.backup_runtime.pending_conflict =
                    Some(PendingServerConflict::from_diff(remote_rev, envelope, re_diff));
                self.backup_runtime.error = None;
                self.backup_runtime.status_msg = None;
                self.store.save_backup_config(&self.backup_cfg);
                return;
            }
            re_diff
        } else {
            diff
        };

        let cur_empty = self.events.is_empty() && self.todos.is_empty();
        if !cur_empty {
            let bdir = self.active_backups_dir();
            if let Err(e) = write_local_backup_snapshot(
                &bdir,
                &self.events,
                &self.todos,
                &self.prefs,
                &self.backup_cfg.device_name,
                true,
            ) {
                self.backup_runtime.error = Some(format!("写入恢复前安全快照失败：{e}"));
                self.store.save_backup_config(&self.backup_cfg);
                return;
            }
        }

        let resolved = apply_sync_resolution(
            live_base.as_ref(),
            &self.events,
            &self.todos,
            &self.prefs,
            &envelope,
            &effective_diff,
            &ResolutionRequest::default(),
        );
        let merged_st_opt =
            self.merge_screen_time_for_sync(local_st, envelope.screen_time.as_ref());
        let resolved_env = match build_backup_envelope_with_screen_time(
            &resolved.events,
            &resolved.todos,
            &resolved.prefs,
            &self.backup_cfg.device_name,
            merged_st_opt.as_ref().map(|(st, _)| st.clone()),
        ) {
            Ok(env) => env,
            Err(e) => {
                self.backup_runtime.error = Some(e);
                self.store.save_backup_config(&self.backup_cfg);
                return;
            }
        };

        match self
            .store
            .apply_backup_restore(&resolved_env, RestoreMode::Replace)
        {
            Ok((_ev_n, _td_n)) => {
                self.apply_reloaded_state_after_restore(RestoreMode::Replace, window, cx);
                let remote_fp =
                    compute_data_fingerprint(&envelope.data.events, &envelope.data.todos);
                self.backup_cfg.last_remote_rev = remote_rev;
                self.backup_cfg.last_synced_fingerprint = format!("{remote_fp:016x}");
                if let Some(ref cs) = envelope.screen_time_checksum {
                    self.backup_cfg.last_screen_time_checksum = cs.clone();
                }
                if remote_rev > 0 {
                    self.store.save_sync_base(&SyncBaseSnapshot {
                        rev: remote_rev,
                        events: envelope.data.events,
                        todos: envelope.data.todos,
                    });
                }
                self.backup_runtime.pending_conflict = None;
                self.backup_runtime.error = None;
                self.store.save_backup_config(&self.backup_cfg);
                self.spawn_server_push_checked(
                    remote_rev,
                    is_manual,
                    merged_st_opt,
                    false,
                    window,
                    cx,
                );
            }
            Err(e) => {
                self.backup_runtime.error = Some(e);
                self.store.save_backup_config(&self.backup_cfg);
            }
        }
    }

    pub(crate) fn export_backup_file(&mut self, cx: &mut Context<Self>) {
        if self.backup_runtime.dialog_open {
            return;
        }
        let events = self.events.clone();
        let todos = self.todos.clone();
        let prefs = self.prefs.clone();
        let device_name = self.backup_cfg.device_name.clone();
        let default_name = format!("day0-{}.day0backup", Local::now().format("%Y%m%d-%H%M"));
        self.backup_runtime.dialog_open = true;
        self.backup_runtime.error = None;

        cx.spawn(async move |weak, cx| {
            let res: Result<Option<std::path::PathBuf>, String> = cx
                .background_executor()
                .spawn(async move {
                    let Some(path) = pick_backup_save_path(&default_name) else {
                        return Ok(None);
                    };
                    let st = if prefs.screen_time_enabled {
                        build_desktop_screen_time_snapshot(
                            prefs.clipflow_data_dir.as_deref(),
                            prefs.lang,
                            &device_name,
                        )
                        .map(|(snapshot, _)| snapshot)
                    } else {
                        None
                    };
                    let env = build_backup_envelope_with_screen_time(
                        &events,
                        &todos,
                        &prefs,
                        &device_name,
                        st,
                    )?;
                    let json = serialize_backup_envelope(&env)?;
                    write_backup_to_path(&path, &json)?;
                    Ok(Some(path))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                this.backup_runtime.dialog_open = false;
                match res {
                    Ok(Some(path)) => {
                        this.backup_runtime.error = None;
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("backup.day0backup");
                        this.backup_runtime.status_msg = Some(name.to_string());
                        this.flash_hint(UiText::of(this.prefs.lang).hint_backup_exported, cx);
                        #[cfg(target_os = "windows")]
                        {
                            let _ = std::process::Command::new("explorer.exe")
                                .arg(format!("/select,{}", path.display()))
                                .spawn();
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        this.backup_runtime.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn choose_restore_backup_file(&mut self, cx: &mut Context<Self>) {
        if self.backup_runtime.dialog_open {
            return;
        }
        self.backup_runtime.dialog_open = true;
        self.backup_runtime.error = None;
        cx.spawn(async move |weak, cx| {
            let res: Result<Option<PendingBackupRestore>, String> = cx
                .background_executor()
                .spawn(async move {
                    let Some(path) = pick_backup_open_path() else {
                        return Ok(None);
                    };
                    let envelope = read_and_verify_backup_file(&path)?;
                    let source_label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup.day0backup")
                        .to_string();
                    Ok(Some(PendingBackupRestore {
                        source_label,
                        envelope,
                    }))
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                this.backup_runtime.dialog_open = false;
                match res {
                    Ok(Some(pending)) => {
                        this.backup_runtime.error = None;
                        this.backup_runtime.pending_restore = Some(pending);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        this.backup_runtime.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_local_snapshot_for_restore(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.backup_runtime.error = None;
        let req_gen = self.backup_runtime.backup_gen;
        cx.spawn(async move |weak, cx| {
            let res: Result<PendingBackupRestore, String> = cx
                .background_executor()
                .spawn(async move {
                    let envelope = read_and_verify_backup_file(&path)?;
                    let source_label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("snapshot.day0backup")
                        .to_string();
                    Ok(PendingBackupRestore {
                        source_label,
                        envelope,
                    })
                })
                .await;

            let _ = weak.update(cx, |this, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                match res {
                    Ok(pending) => {
                        this.backup_runtime.error = None;
                        this.backup_runtime.pending_restore = Some(pending);
                    }
                    Err(e) => {
                        this.backup_runtime.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_reloaded_state_after_restore(
        &mut self,
        mode: RestoreMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.backup_runtime.backup_gen = self.backup_runtime.backup_gen.wrapping_add(1);
        self.backup_runtime.busy = false;
        self.inflight_google_creates.clear();
        self.events = self.store.load_events();
        self.todos = self.store.load_todos();
        self.bump_events_rev();
        self.bump_todos_rev();
        self.last_backup_data_rev = self.data_rev();
        if mode == RestoreMode::Replace {
            let prev_lang = self.prefs.lang;
            let mut next_prefs = self.store.load_prefs();
            if !next_prefs.screen_time_enabled {
                if next_prefs.view_mode == ViewMode::ScreenTime {
                    next_prefs.view_mode = ViewMode::Grid;
                }
                next_prefs.grid_compare_screen_time = false;
            }
            self.prefs = next_prefs;
            self.sync_ui_after_prefs_reload(prev_lang, window, cx);
        }
        self.history = HistoryStack::new();
        self.draft = None;
        self.draft_last = None;
        self.day_peek = None;
        self.day_peek_last = None;
        self.agenda_peek = None;
        self.clear_transient_interaction_state(window, cx);
        self.month_dark_anims.clear();
        self.year_index_cache.borrow_mut().take();
        let new_fp = compute_data_fingerprint(&self.events, &self.todos);
        self.backup_runtime.last_fingerprint = new_fp;
        let bdir = self.active_backups_dir();
        self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
        new_fp
    }

    pub(crate) fn confirm_restore_backup(
        &mut self,
        mode: RestoreMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.backup_runtime.pending_restore.take() else {
            return;
        };
        if mode == RestoreMode::Replace {
            let bdir = self.active_backups_dir();
            if let Err(e) = write_local_backup_snapshot(
                &bdir,
                &self.events,
                &self.todos,
                &self.prefs,
                &self.backup_cfg.device_name,
                true,
            ) {
                self.backup_runtime.error = Some(format!("写入恢复前安全快照失败：{e}"));
                self.backup_runtime.pending_restore = Some(pending);
                cx.notify();
                return;
            }
        }

        match self.store.apply_backup_restore(&pending.envelope, mode) {
            Ok((ev_n, td_n)) => {
                self.apply_reloaded_state_after_restore(mode, window, cx);
                self.backup_cfg.last_synced_fingerprint.clear();
                self.backup_cfg.last_local_edit_ts = chrono::Utc::now().timestamp();
                self.store.clear_sync_base();
                self.store.save_backup_config(&self.backup_cfg);
                self.backup_runtime.pending_conflict = None;
                self.backup_runtime.pending_post_edit_sync = false;
                self.backup_runtime.error = None;
                let summary = match self.prefs.lang {
                    AppLang::Zh => format!("已恢复 {ev_n} 条日程 / {td_n} 项待办"),
                    AppLang::Ja => format!("予定 {ev_n}件 / タスク {td_n}件を復元"),
                };
                self.backup_runtime.status_msg = Some(summary);
                self.flash_hint(UiText::of(self.prefs.lang).hint_backup_restored, cx);
            }
            Err(e) => {
                self.backup_runtime.error = Some(e);
            }
        }
        cx.notify();
    }

    pub(crate) fn cancel_restore_backup(&mut self, cx: &mut Context<Self>) {
        if self.backup_runtime.pending_restore.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn set_backup_auto_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.backup_cfg.auto_enabled = enabled;
        self.store.save_backup_config(&self.backup_cfg);
        let bdir = self.active_backups_dir();
        self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
        cx.notify();
    }

    pub(crate) fn set_backup_interval(&mut self, interval: BackupInterval, cx: &mut Context<Self>) {
        if self.backup_cfg.interval != interval {
            self.backup_cfg.interval = interval;
            self.store.save_backup_config(&self.backup_cfg);
            cx.notify();
        }
    }

    pub(crate) fn toggle_backup_snapshots(&mut self, cx: &mut Context<Self>) {
        self.backup_runtime.snapshots_open = !self.backup_runtime.snapshots_open;
        if self.backup_runtime.snapshots_open {
            let bdir = self.active_backups_dir();
            self.backup_runtime.local_snapshots = list_local_backup_snapshots(&bdir);
        }
        cx.notify();
    }

    pub(crate) fn set_backup_server_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.backup_cfg.server_enabled != enabled {
            self.backup_cfg.server_enabled = enabled;
            self.backup_runtime.error = None;
            self.backup_runtime.status_msg = None;
            if !enabled {
                self.backup_runtime.pending_conflict = None;
            }
            self.store.save_backup_config(&self.backup_cfg);
            cx.notify();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_remote_backup_outcome(
        &mut self,
        outcome: RemoteBackupOutcome,
        now_ts: i64,
        local_fp_hex: &str,
        is_manual: bool,
        allow_auto_merge: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            RemoteBackupOutcome::Skipped => {
                self.store.save_backup_config(&self.backup_cfg);
                if is_manual {
                    let done = UiText::of(self.prefs.lang).hint_backup_done;
                    self.backup_runtime.status_msg = Some(done.to_string());
                    self.flash_hint(done, cx);
                }
            }
            RemoteBackupOutcome::UpToDate { rev } => {
                self.backup_runtime.error = None;
                self.backup_runtime.pending_conflict = None;
                if rev > 0 {
                    self.backup_cfg.last_remote_rev = rev;
                }
                self.backup_cfg.last_remote_backup_ts = now_ts;
                if self.backup_cfg.last_synced_fingerprint.trim().is_empty() {
                    self.backup_cfg.last_synced_fingerprint = local_fp_hex.to_string();
                }
                if rev > 0 && self.load_valid_sync_base().is_none() {
                    let cur_fp = compute_data_fingerprint(&self.events, &self.todos);
                    if format!("{cur_fp:016x}") == local_fp_hex {
                        self.persist_current_sync_base(rev);
                    }
                }
                self.store.save_backup_config(&self.backup_cfg);
                if is_manual {
                    let up_to_date = UiText::of(self.prefs.lang).backup_up_to_date;
                    self.backup_runtime.status_msg = Some(if rev > 0 {
                        format!("Rev #{rev}")
                    } else {
                        up_to_date.to_string()
                    });
                    self.flash_hint(up_to_date, cx);
                }
            }
            RemoteBackupOutcome::Pushed {
                rev,
                st_checksum,
                synced_events,
                synced_todos,
            } => {
                self.backup_runtime.error = None;
                self.backup_runtime.pending_conflict = None;
                if rev > 0 {
                    self.backup_cfg.last_remote_rev = rev;
                    self.store.save_sync_base(&SyncBaseSnapshot {
                        rev,
                        events: synced_events,
                        todos: synced_todos,
                    });
                }
                self.backup_cfg.last_remote_backup_ts = now_ts;
                self.backup_cfg.last_synced_fingerprint = local_fp_hex.to_string();
                if let Some(cs) = st_checksum {
                    self.backup_cfg.last_screen_time_checksum = cs;
                }
                self.store.save_backup_config(&self.backup_cfg);
                if is_manual {
                    let done = UiText::of(self.prefs.lang).hint_backup_done;
                    self.backup_runtime.status_msg = Some(if rev > 0 {
                        format!("Rev #{rev}")
                    } else {
                        done.to_string()
                    });
                    self.flash_hint(done, cx);
                }
            }
            RemoteBackupOutcome::AutoPull {
                remote_rev,
                envelope,
                local_st,
            } => {
                if !is_manual && self.drag.is_some() {
                    self.backup_runtime.pending_post_edit_sync = true;
                    return;
                }
                // 若网络在途期间用户在本地做了新编辑，基于实时本地态重算三向差异：可静默合并且无冲突则自动合并，否则弹冲突提醒
                let cur_fp = compute_data_fingerprint(&self.events, &self.todos);
                let cur_fp_hex = format!("{cur_fp:016x}");
                if cur_fp_hex != local_fp_hex {
                    let live_base = self.load_valid_sync_base();
                    let diff = compute_sync_diff(
                        live_base.as_ref(),
                        &self.events,
                        &self.todos,
                        self.backup_cfg.last_local_edit_ts,
                        &envelope,
                        remote_rev,
                        self.backup_cfg.last_remote_rev,
                    );
                    if diff.can_auto_merge {
                        self.apply_auto_merge_and_push(
                            remote_rev,
                            envelope,
                            diff,
                            local_st,
                            &cur_fp_hex,
                            is_manual,
                            window,
                            cx,
                        );
                    } else {
                        self.backup_runtime.pending_conflict =
                            Some(PendingServerConflict::from_diff(remote_rev, envelope, diff));
                        self.backup_runtime.error = None;
                        self.backup_runtime.status_msg = None;
                        self.store.save_backup_config(&self.backup_cfg);
                    }
                    return;
                }

                let cur_empty = self.events.is_empty() && self.todos.is_empty();
                if !cur_empty {
                    let bdir = self.active_backups_dir();
                    if let Err(e) = write_local_backup_snapshot(
                        &bdir,
                        &self.events,
                        &self.todos,
                        &self.prefs,
                        &self.backup_cfg.device_name,
                        true,
                    ) {
                        self.backup_runtime.error = Some(format!("写入恢复前安全快照失败：{e}"));
                        self.store.save_backup_config(&self.backup_cfg);
                        return;
                    }
                }

                match self
                    .store
                    .apply_backup_restore(&envelope, RestoreMode::Replace)
                {
                    Ok((_ev_n, _td_n)) => {
                        let new_fp = self.apply_reloaded_state_after_restore(
                            RestoreMode::Replace,
                            window,
                            cx,
                        );
                        self.backup_cfg.last_remote_rev = remote_rev;
                        self.backup_cfg.last_remote_backup_ts = now_ts;
                        self.backup_cfg.last_synced_fingerprint = format!("{new_fp:016x}");
                        if let Some(ref cs) = envelope.screen_time_checksum {
                            self.backup_cfg.last_screen_time_checksum = cs.clone();
                        }
                        self.persist_current_sync_base(remote_rev);
                        self.backup_runtime.pending_conflict = None;
                        self.backup_runtime.error = None;
                        self.store.save_backup_config(&self.backup_cfg);
                        if is_manual {
                            let restored = UiText::of(self.prefs.lang).hint_backup_restored;
                            self.backup_runtime.status_msg = Some(if remote_rev > 0 {
                                format!("Rev #{remote_rev}")
                            } else {
                                restored.to_string()
                            });
                            self.flash_hint(restored, cx);
                        }
                        // 若桌面端有更新的屏幕时间快照且拉取后的配置仍开启屏幕时间，基于刚拉取的最新日历与 remote_rev 补推一次，不丢失移动端日历修改
                        if self.prefs.screen_time_enabled {
                            if let Some((st, st_cs)) = local_st {
                                if envelope.screen_time_checksum.as_deref() != Some(st_cs.as_str())
                                {
                                    self.spawn_server_push_checked(
                                        remote_rev,
                                        is_manual,
                                        Some((st, st_cs)),
                                        true,
                                        window,
                                        cx,
                                    );
                                }
                            }
                        }
                    }
                    Err(e) => {
                        self.backup_runtime.error = Some(e);
                        self.store.save_backup_config(&self.backup_cfg);
                    }
                }
            }
            RemoteBackupOutcome::AutoMerge {
                remote_rev,
                envelope,
                diff,
                local_st,
            } => {
                self.apply_auto_merge_and_push(
                    remote_rev,
                    envelope,
                    diff,
                    local_st,
                    local_fp_hex,
                    is_manual,
                    window,
                    cx,
                );
            }
            RemoteBackupOutcome::Conflict {
                remote_rev,
                envelope,
                diff,
            } => {
                let cur_fp = compute_data_fingerprint(&self.events, &self.todos);
                let cur_fp_hex = format!("{cur_fp:016x}");
                let final_diff = if cur_fp_hex != local_fp_hex {
                    let live_base = self.load_valid_sync_base();
                    let re_diff = compute_sync_diff(
                        live_base.as_ref(),
                        &self.events,
                        &self.todos,
                        self.backup_cfg.last_local_edit_ts,
                        &envelope,
                        remote_rev,
                        self.backup_cfg.last_remote_rev,
                    );
                    if allow_auto_merge
                        && remote_rev > self.backup_cfg.last_remote_rev
                        && re_diff.can_auto_merge
                    {
                        self.apply_auto_merge_and_push(
                            remote_rev,
                            envelope,
                            re_diff,
                            None,
                            &cur_fp_hex,
                            is_manual,
                            window,
                            cx,
                        );
                        return;
                    }
                    re_diff
                } else {
                    diff
                };
                self.backup_runtime.pending_conflict = Some(PendingServerConflict::from_diff(
                    remote_rev, envelope, final_diff,
                ));
                self.backup_runtime.error = None;
                self.backup_runtime.status_msg = None;
                self.store.save_backup_config(&self.backup_cfg);
            }
            RemoteBackupOutcome::Failed(err) => {
                self.backup_runtime.last_remote_attempt_ts = now_ts;
                self.backup_runtime.error = Some(err);
                self.store.save_backup_config(&self.backup_cfg);
            }
        }
    }

    fn spawn_server_push_checked(
        &mut self,
        expected_head_rev: u64,
        is_manual: bool,
        prebuilt_st: Option<(ScreenTimeSyncSnapshot, String)>,
        allow_auto_merge: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.backup_runtime.busy = true;
        self.backup_runtime.error = None;
        if is_manual {
            self.backup_runtime.status_msg = None;
        }
        let req_gen = self.backup_runtime.backup_gen;
        let events = self.events.clone();
        let todos = self.todos.clone();
        let prefs = self.prefs.clone();
        let cfg = self.backup_cfg.clone();
        let sync_base = self.load_valid_sync_base();
        let fp = compute_data_fingerprint(&events, &todos);
        let local_fp_hex = format!("{fp:016x}");
        cx.notify();

        cx.spawn_in(window, async move |weak, cx| {
            let (now_ts, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let st_opt = if prefs.screen_time_enabled {
                        let live_st = build_desktop_screen_time_snapshot(
                            prefs.clipflow_data_dir.as_deref(),
                            prefs.lang,
                            &cfg.device_name,
                        );
                        match (prebuilt_st, live_st) {
                            (Some((pre, pre_cs)), Some((live, _))) => {
                                let merged = merge_screen_time_snapshots(&pre, &live);
                                match compute_screen_time_checksum(&merged) {
                                    Ok(cs) => Some((merged, cs)),
                                    Err(_) => Some((pre, pre_cs)),
                                }
                            }
                            (None, Some(pair)) => Some(pair),
                            (Some(pair), None) => Some(pair),
                            (None, None) => None,
                        }
                    } else {
                        prebuilt_st
                    };
                    let outcome = match build_backup_envelope_with_screen_time(
                        &events,
                        &todos,
                        &prefs,
                        &cfg.device_name,
                        st_opt.as_ref().map(|(st, _)| st.clone()),
                    )
                    .and_then(|env| serialize_backup_envelope(&env))
                    {
                        Ok(json) => match upload_backup_to_server_checked(
                            &cfg.server_url,
                            &cfg.server_token,
                            &json,
                            Some(expected_head_rev),
                        ) {
                            Ok(new_rev) => RemoteBackupOutcome::Pushed {
                                rev: new_rev,
                                st_checksum: st_opt.map(|(_, cs)| cs),
                                synced_events: events,
                                synced_todos: todos,
                            },
                            Err(UploadServerError::Conflict { head_rev }) => {
                                let resolved_rev = if head_rev > 0 {
                                    head_rev
                                } else {
                                    fetch_server_head_rev(&cfg.server_url, &cfg.server_token)
                                        .unwrap_or(0)
                                };
                                match fetch_latest_backup_from_server(
                                    &cfg.server_url,
                                    &cfg.server_token,
                                ) {
                                    Ok(envelope) => {
                                        let classified = classify_remote_divergence(
                                            &cfg,
                                            sync_base.as_ref(),
                                            &events,
                                            &todos,
                                            resolved_rev,
                                            envelope,
                                            st_opt,
                                        );
                                        if !allow_auto_merge || resolved_rev <= expected_head_rev {
                                            match classified {
                                                RemoteBackupOutcome::AutoMerge {
                                                    remote_rev,
                                                    envelope,
                                                    diff,
                                                    ..
                                                } => RemoteBackupOutcome::Conflict {
                                                    remote_rev,
                                                    envelope,
                                                    diff,
                                                },
                                                other => other,
                                            }
                                        } else {
                                            classified
                                        }
                                    }
                                    Err(e) => RemoteBackupOutcome::Failed(e),
                                }
                            }
                            Err(UploadServerError::Failed(e)) => RemoteBackupOutcome::Failed(e),
                        },
                        Err(e) => RemoteBackupOutcome::Failed(e),
                    };
                    (chrono::Utc::now().timestamp(), outcome)
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                this.backup_runtime.busy = false;
                this.handle_remote_backup_outcome(
                    outcome,
                    now_ts,
                    &local_fp_hex,
                    is_manual,
                    allow_auto_merge,
                    window,
                    cx,
                );
                this.maybe_flush_pending_post_edit_sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply_conflict_resolution(
        &mut self,
        override_opt: Option<GlobalResolutionOverride>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backup_runtime.busy {
            return;
        }
        self.sync_backup_server_inputs(cx);
        let Some(mut conflict) = self.backup_runtime.pending_conflict.take() else {
            return;
        };

        let live_base = self.load_valid_sync_base();
        let effective_diff = if override_opt.is_none() {
            let live_diff = compute_sync_diff(
                live_base.as_ref(),
                &self.events,
                &self.todos,
                self.backup_cfg.last_local_edit_ts,
                &conflict.envelope,
                conflict.remote_rev,
                self.backup_cfg.last_remote_rev,
            );
            let has_unseen_conflict = live_diff
                .event_conflicts
                .iter()
                .any(|ec| !conflict.choices.contains_key(&ec.conflict_id))
                || live_diff
                    .todo_conflicts
                    .iter()
                    .any(|tc| !conflict.choices.contains_key(&tc.conflict_id));
            if has_unseen_conflict {
                conflict.refresh_diff(live_diff);
                conflict.sheet_open = true;
                conflict.overflow_open = false;
                self.backup_runtime.pending_conflict = Some(conflict);
                cx.notify();
                return;
            }
            live_diff
        } else {
            conflict.diff.clone()
        };

        let cur_empty = self.events.is_empty() && self.todos.is_empty();
        if !cur_empty {
            let bdir = self.active_backups_dir();
            if let Err(e) = write_local_backup_snapshot(
                &bdir,
                &self.events,
                &self.todos,
                &self.prefs,
                &self.backup_cfg.device_name,
                true,
            ) {
                self.backup_runtime.error = Some(format!("写入恢复前安全快照失败：{e}"));
                self.backup_runtime.pending_conflict = Some(conflict);
                cx.notify();
                return;
            }
        }

        let req = ResolutionRequest {
            choices: conflict.choices.clone(),
            excluded_safe_ids: conflict.excluded_safe_ids.clone(),
            global_override: override_opt,
        };
        let resolved = apply_sync_resolution(
            live_base.as_ref(),
            &self.events,
            &self.todos,
            &self.prefs,
            &conflict.envelope,
            &effective_diff,
            &req,
        );

        let (restore_st_opt, push_st_opt): (
            Option<ScreenTimeSyncSnapshot>,
            Option<(ScreenTimeSyncSnapshot, String)>,
        ) = match override_opt {
            Some(GlobalResolutionOverride::UseAllLocal) => (None, None),
            Some(GlobalResolutionOverride::UseAllRemote) => {
                (conflict.envelope.screen_time.clone(), None)
            }
            None => {
                let merged =
                    self.merge_screen_time_for_sync(None, conflict.envelope.screen_time.as_ref());
                (merged.as_ref().map(|(st, _)| st.clone()), merged)
            }
        };

        let resolved_env = match build_backup_envelope_with_screen_time(
            &resolved.events,
            &resolved.todos,
            &resolved.prefs,
            &self.backup_cfg.device_name,
            restore_st_opt,
        ) {
            Ok(env) => env,
            Err(e) => {
                self.backup_runtime.error = Some(e);
                self.backup_runtime.pending_conflict = Some(conflict);
                cx.notify();
                return;
            }
        };

        match self
            .store
            .apply_backup_restore(&resolved_env, RestoreMode::Replace)
        {
            Ok((_ev_n, _td_n)) => {
                let new_fp =
                    self.apply_reloaded_state_after_restore(RestoreMode::Replace, window, cx);
                if override_opt == Some(GlobalResolutionOverride::UseAllRemote) {
                    let now_ts = chrono::Utc::now().timestamp();
                    self.backup_cfg.last_remote_rev = conflict.remote_rev;
                    self.backup_cfg.last_remote_backup_ts = now_ts;
                    self.backup_cfg.last_synced_fingerprint = format!("{new_fp:016x}");
                    if let Some(ref cs) = conflict.envelope.screen_time_checksum {
                        self.backup_cfg.last_screen_time_checksum = cs.clone();
                    }
                    self.persist_current_sync_base(conflict.remote_rev);
                    self.store.save_backup_config(&self.backup_cfg);
                    self.backup_runtime.error = None;
                    let resolved_msg = UiText::of(self.prefs.lang).conflict_resolved_hint;
                    self.backup_runtime.status_msg = Some(if conflict.remote_rev > 0 {
                        format!("Rev #{}", conflict.remote_rev)
                    } else {
                        resolved_msg.to_string()
                    });
                    self.flash_hint(resolved_msg, cx);
                    cx.notify();
                } else {
                    let remote_fp = compute_data_fingerprint(
                        &conflict.envelope.data.events,
                        &conflict.envelope.data.todos,
                    );
                    self.backup_cfg.last_remote_rev = conflict.remote_rev;
                    self.backup_cfg.last_synced_fingerprint = format!("{remote_fp:016x}");
                    if let Some(ref cs) = conflict.envelope.screen_time_checksum {
                        self.backup_cfg.last_screen_time_checksum = cs.clone();
                    }
                    if conflict.remote_rev > 0 {
                        self.store.save_sync_base(&SyncBaseSnapshot {
                            rev: conflict.remote_rev,
                            events: conflict.envelope.data.events,
                            todos: conflict.envelope.data.todos,
                        });
                    }
                    self.store.save_backup_config(&self.backup_cfg);
                    self.spawn_server_push_checked(
                        conflict.remote_rev,
                        true,
                        push_st_opt,
                        false,
                        window,
                        cx,
                    );
                }
            }
            Err(e) => {
                self.backup_runtime.error = Some(e);
                self.backup_runtime.pending_conflict = Some(conflict);
                cx.notify();
            }
        }
    }

    pub(crate) fn run_backup_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backup_runtime.busy {
            return;
        }
        self.sync_backup_server_inputs(cx);
        self.backup_runtime.busy = true;
        self.backup_runtime.error = None;
        self.backup_runtime.status_msg = None;
        let req_gen = self.backup_runtime.backup_gen;
        cx.notify();

        let events = self.events.clone();
        let todos = self.todos.clone();
        let prefs = self.prefs.clone();
        let cfg = self.backup_cfg.clone();
        let sync_base = self.load_valid_sync_base();
        let backup_dir = self.active_backups_dir();
        let cur_data_rev = self.data_rev();
        let fp = compute_data_fingerprint(&events, &todos);
        let local_fp_hex = format!("{fp:016x}");
        let local_empty = events.is_empty() && todos.is_empty();

        cx.spawn_in(window, async move |weak, cx| {
            let local_fp_bg = local_fp_hex.clone();
            let res: Result<BackupSyncJobOutput, String> = cx
                .background_executor()
                .spawn(async move {
                    let st_opt = if prefs.screen_time_enabled {
                        build_desktop_screen_time_snapshot(
                            prefs.clipflow_data_dir.as_deref(),
                            prefs.lang,
                            &cfg.device_name,
                        )
                    } else {
                        None
                    };
                    let (_path, _env, json) = write_local_backup_snapshot_with_screen_time(
                        &backup_dir,
                        &events,
                        &todos,
                        &prefs,
                        &cfg.device_name,
                        false,
                        st_opt.as_ref().map(|(st, _)| st.clone()),
                    )?;
                    let _ = prune_local_backup_snapshots(&backup_dir);
                    let snapshots = list_local_backup_snapshots(&backup_dir);
                    let now_ts = chrono::Utc::now().timestamp();
                    let remote = if cfg.server_enabled {
                        execute_remote_3way_sync(
                            &cfg,
                            &events,
                            &todos,
                            &prefs,
                            sync_base.as_ref(),
                            Some(json),
                            &local_fp_bg,
                            local_empty,
                            st_opt,
                        )
                    } else {
                        RemoteBackupOutcome::Skipped
                    };
                    Ok(BackupSyncJobOutput {
                        local_written: true,
                        snapshots: Some(snapshots),
                        now_ts,
                        remote,
                    })
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                this.backup_runtime.busy = false;
                match res {
                    Ok(out) => {
                        if out.local_written {
                            if let Some(snaps) = out.snapshots {
                                this.backup_runtime.local_snapshots = snaps;
                            }
                            this.backup_runtime.last_fingerprint = fp;
                            this.last_backup_data_rev = cur_data_rev;
                            this.backup_cfg.last_local_backup_ts = out.now_ts;
                        }
                        this.handle_remote_backup_outcome(
                            out.remote,
                            out.now_ts,
                            &local_fp_hex,
                            true,
                            true,
                            window,
                            cx,
                        );
                    }
                    Err(err) => {
                        this.backup_runtime.error = Some(err);
                    }
                }
                this.maybe_flush_pending_post_edit_sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn restore_from_backup_server(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.backup_runtime.busy {
            return;
        }
        self.sync_backup_server_inputs(cx);
        self.backup_runtime.busy = true;
        self.backup_runtime.error = None;
        self.backup_runtime.status_msg = None;
        let req_gen = self.backup_runtime.backup_gen;
        cx.notify();

        let url = self.backup_cfg.server_url.clone();
        let token = self.backup_cfg.server_token.clone();
        let lang = self.prefs.lang;

        cx.spawn_in(window, async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { fetch_latest_backup_from_server(&url, &token) })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                this.backup_runtime.busy = false;
                match res {
                    Ok(envelope) => {
                        let source_label = match lang {
                            AppLang::Zh => format!("云端快照 ({})", envelope.device_name),
                            AppLang::Ja => format!("サーバー ({})", envelope.device_name),
                        };
                        this.backup_runtime.pending_restore = Some(PendingBackupRestore {
                            source_label,
                            envelope,
                        });
                    }
                    Err(e) => {
                        this.backup_runtime.error = Some(e);
                    }
                }
                this.maybe_flush_pending_post_edit_sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn maybe_run_auto_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.backup_cfg.auto_enabled
            || self.backup_runtime.busy
            || self.backup_runtime.pending_conflict.is_some()
        {
            return;
        }
        self.sync_backup_server_inputs(cx);
        let now_ts = chrono::Utc::now().timestamp();
        let cur_data_rev = self.data_rev();
        let interval_secs = self.backup_cfg.interval.secs();
        let local_backoff_ok = now_ts - self.backup_runtime.last_local_attempt_ts >= 300;
        let is_first_baseline = self.backup_cfg.last_local_backup_ts <= 0
            && (!self.events.is_empty() || !self.todos.is_empty());
        let local_interval_due = is_first_baseline
            || (now_ts - self.backup_cfg.last_local_backup_ts >= interval_secs);
        let local_due = local_backoff_ok
            && (is_first_baseline
                || (cur_data_rev != self.last_backup_data_rev && local_interval_due));
        let remote_st_due = self.backup_cfg.has_valid_server()
            && self.prefs.screen_time_enabled
            && (now_ts - self.backup_cfg.last_remote_backup_ts >= interval_secs)
            && (now_ts - self.backup_runtime.last_remote_attempt_ts >= 300);
        if !local_due && !remote_st_due {
            return;
        }
        let fp = compute_data_fingerprint(&self.events, &self.todos);
        let data_changed = is_first_baseline
            || (cur_data_rev != self.last_backup_data_rev
                && fp != self.backup_runtime.last_fingerprint);
        if !data_changed && !remote_st_due {
            self.last_backup_data_rev = cur_data_rev;
            return;
        }

        self.backup_runtime.busy = true;
        let req_gen = self.backup_runtime.backup_gen;
        let events = self.events.clone();
        let todos = self.todos.clone();
        let prefs = self.prefs.clone();
        let cfg = self.backup_cfg.clone();
        let sync_base = self.load_valid_sync_base();
        let backup_dir = self.active_backups_dir();
        let local_fp_hex = format!("{fp:016x}");
        let local_empty = events.is_empty() && todos.is_empty();

        cx.spawn_in(window, async move |weak, cx| {
            let local_fp_bg = local_fp_hex.clone();
            let res: Result<BackupSyncJobOutput, String> = cx
                .background_executor()
                .spawn(async move {
                    let st_opt = if prefs.screen_time_enabled {
                        build_desktop_screen_time_snapshot(
                            prefs.clipflow_data_dir.as_deref(),
                            prefs.lang,
                            &cfg.device_name,
                        )
                    } else {
                        None
                    };
                    let has_fresh_st = st_opt
                        .as_ref()
                        .is_some_and(|(_, cs)| !cs.is_empty() && cs != &cfg.last_screen_time_checksum);
                    let need_local_write = local_backoff_ok
                        && (is_first_baseline
                            || (local_due && data_changed)
                            || (has_fresh_st && local_interval_due));

                    let (local_written, snapshots, pre_json) = if need_local_write {
                        let (_path, _env, json) = write_local_backup_snapshot_with_screen_time(
                            &backup_dir,
                            &events,
                            &todos,
                            &prefs,
                            &cfg.device_name,
                            false,
                            st_opt.as_ref().map(|(st, _)| st.clone()),
                        )?;
                        let _ = prune_local_backup_snapshots(&backup_dir);
                        let snaps = list_local_backup_snapshots(&backup_dir);
                        (true, Some(snaps), Some(json))
                    } else {
                        (false, None, None)
                    };

                    let now_ts = chrono::Utc::now().timestamp();
                    let remote = if cfg.has_valid_server() {
                        execute_remote_3way_sync(
                            &cfg,
                            &events,
                            &todos,
                            &prefs,
                            sync_base.as_ref(),
                            pre_json,
                            &local_fp_bg,
                            local_empty,
                            st_opt,
                        )
                    } else {
                        RemoteBackupOutcome::Skipped
                    };

                    Ok(BackupSyncJobOutput {
                        local_written,
                        snapshots,
                        now_ts,
                        remote,
                    })
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                if this.backup_runtime.backup_gen != req_gen {
                    return;
                }
                this.backup_runtime.busy = false;
                match res {
                    Ok(out) => {
                        if out.local_written {
                            if let Some(snaps) = out.snapshots {
                                this.backup_runtime.local_snapshots = snaps;
                            }
                            this.backup_runtime.last_fingerprint = fp;
                            this.last_backup_data_rev = cur_data_rev;
                            this.backup_cfg.last_local_backup_ts = out.now_ts;
                            this.backup_runtime.error = None;
                        }
                        this.handle_remote_backup_outcome(
                            out.remote,
                            out.now_ts,
                            &local_fp_hex,
                            false,
                            true,
                            window,
                            cx,
                        );
                    }
                    Err(err) => {
                        this.backup_runtime.last_local_attempt_ts =
                            chrono::Utc::now().timestamp();
                        this.backup_runtime.error = Some(err);
                    }
                }
                this.maybe_flush_pending_post_edit_sync(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_day_marker_popover(
        &mut self,
        day: NaiveDate,
        anchor: Point<Pixels>,
        allow_dark_cell: bool,
        cx: &mut Context<Self>,
    ) {
        if self.drag.as_ref().is_some_and(|d| d.active) {
            return;
        }
        self.span_menu_open = false;
        self.settings_open = false;
        self.day_peek = None;
        self.day_marker = Some(DayMarkerPopover {
            day,
            anchor,
            allow_dark_cell,
        });
        cx.notify();
    }

    pub(crate) fn close_day_marker_popover(&mut self, cx: &mut Context<Self>) {
        if self.day_marker.take().is_some() {
            cx.notify();
        }
    }

    /// 设置或清除某一天的用户自定义场景图标（如出行飞机）并持久化。
    pub(crate) fn set_day_icon(
        &mut self,
        day: NaiveDate,
        icon_key: Option<String>,
        cx: &mut Context<Self>,
    ) {
        match icon_key {
            Some(k) if !k.is_empty() => {
                self.prefs.day_icons.insert(day, k);
            }
            _ => {
                self.prefs.day_icons.remove(&day);
            }
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        let Some(draft) = self.draft.take() else {
            return;
        };
        let is_new = draft.id.is_none();
        let occ_date = draft.occurrence_date;
        let title = self.draft_title_input.read(cx).value().trim().to_string();
        let notes = self.draft_notes_input.read(cx).value().trim().to_string();
        let txt = UiText::of(self.prefs.lang);
        let title = if title.is_empty() {
            txt.untitled_event.to_string()
        } else {
            title
        };
        let ev = draft.into_event(title, notes, self.prefs.day_end_mins());
        if !is_new {
            if let Some(orig) = self.events.iter().find(|e| e.id == ev.id).cloned() {
                if orig.recurrence.is_recurring() {
                    let occ = occ_date.unwrap_or(orig.start_date);
                    self.pending_recurring_action = Some(PendingRecurringAction::new(
                        &orig,
                        occ,
                        RecurringMutationOp::Update { event: ev },
                        "更新重复日程",
                    ));
                    window.focus(&self.focus_handle, cx);
                    cx.notify();
                    return;
                }
            }
        }
        self.commit_event_change(if is_new { "新建日程" } else { "更新日程" }, ev, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn delete_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        let Some(draft) = self.draft.take() else {
            return;
        };
        let occ_date = draft.occurrence_date;
        if let Some(id) = draft.id {
            self.delete_event_on(&id, occ_date, window, cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn reset_draft_exception(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prep_slider.update(cx, |s, cx| s.cancel_drag(cx));
        self.ruler_drag = None;
        self.ruler_expanded = false;
        self.popover_time_picker = 0;
        self.popover_icon_picker = false;
        let Some(draft) = self.draft.take() else {
            return;
        };
        if let Some(id) = draft.id {
            self.reset_recurring_exception(&id, cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_recurring_scope_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_recurring_action.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn apply_recurring_mutation_scope(
        &mut self,
        scope: RecurringScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.pending_recurring_action.take() else {
            return;
        };
        match plan_recurring_mutation(
            &self.events,
            &pending.master_id,
            pending.occurrence_date,
            scope,
            pending.op,
        ) {
            Ok(plan) => {
                self.execute_recurring_plan(plan, pending.label, cx);
            }
            Err(err) => {
                eprintln!("[day0-recurrence] plan_recurring_mutation failed: {err}");
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn reset_recurring_exception(&mut self, exception_id: &str, cx: &mut Context<Self>) {
        let Some(ex) = self.events.iter().find(|e| e.id == exception_id).cloned() else {
            return;
        };
        let orig_date = ex.original_start_date.unwrap_or(ex.start_date);
        match plan_recurring_mutation(
            &self.events,
            exception_id,
            orig_date,
            RecurringScope::This,
            RecurringMutationOp::ResetException,
        ) {
            Ok(plan) => {
                self.execute_recurring_plan(plan, "恢复为系列默认".to_string(), cx);
            }
            Err(err) => {
                eprintln!("[day0-recurrence] reset_recurring_exception failed: {err}");
            }
        }
        cx.notify();
    }

    fn execute_recurring_plan(
        &mut self,
        mut plan: RecurringMutationPlan,
        label: String,
        cx: &mut Context<Self>,
    ) {
        let live_deleted: Vec<CalendarEvent> = plan
            .delete_ids
            .iter()
            .filter_map(|id| self.events.iter().find(|e| e.id == *id).cloned())
            .collect();

        for ev in &mut plan.upserts {
            if let Some(cur) = self.events.iter().find(|e| e.id == ev.id) {
                if cur.external_id.is_some() && ev.external_id.is_none() {
                    ev.external_source = cur.external_source.clone();
                    ev.external_id = cur.external_id.clone();
                }
            }
        }

        if self
            .store
            .apply_event_batch(&plan.upserts, &plan.delete_ids)
            .is_err()
        {
            return;
        }

        let mut todos_touched = false;
        for del_id in &plan.delete_ids {
            self.events.retain(|e| e.id != *del_id);
            for todo in &mut self.todos {
                if todo.scheduled_event_id.as_deref() == Some(del_id.as_str()) {
                    todo.scheduled_event_id = None;
                    let _ = self.store.upsert_todo(todo);
                    todos_touched = true;
                }
            }
            if self
                .agenda_peek
                .as_ref()
                .is_some_and(|(pid, _)| pid == del_id)
            {
                self.agenda_peek = None;
            }
            if self.draft.as_ref().and_then(|d| d.id.as_deref()) == Some(del_id.as_str()) {
                self.draft = None;
            }
            if self
                .focus_spotlight
                .as_ref()
                .is_some_and(|(sid, _, _)| sid == del_id)
            {
                self.focus_spotlight = None;
            }
        }
        if todos_touched {
            self.bump_todos_rev();
        }

        for ev in &plan.upserts {
            self.apply_event_upsert_in_mem(ev.clone());
        }
        for removed in &live_deleted {
            self.delete_event_from_google_if_connected(removed, cx);
        }
        for ev in plan.upserts {
            self.push_event_to_google_if_connected(ev, cx);
        }

        self.bump_events_rev();
        self.note_local_data_edit(cx);
        self.history.push(UndoAction::MutateEventSet {
            label: label.clone(),
            before: plan.undo_before,
            after: plan.undo_after,
        });
        self.flash_hint(UiText::action_done_hint(self.prefs.lang, &label), cx);
    }

    fn apply_event_set_transition(
        &mut self,
        from: &[CalendarEvent],
        to: &[CalendarEvent],
        cx: &mut Context<Self>,
    ) {
        let target_ids: HashSet<&str> = to.iter().map(|e| e.id.as_str()).collect();
        let mut delete_ids: Vec<String> = Vec::new();
        let mut live_deleted: Vec<CalendarEvent> = Vec::new();
        for prev in from {
            if !target_ids.contains(prev.id.as_str()) {
                delete_ids.push(prev.id.clone());
                let live = self
                    .events
                    .iter()
                    .find(|e| e.id == prev.id)
                    .cloned()
                    .unwrap_or_else(|| prev.clone());
                live_deleted.push(live);
            }
        }

        let mut upserts: Vec<CalendarEvent> = Vec::with_capacity(to.len());
        for ev in to {
            let mut next = ev.clone();
            if let Some(cur) = self.events.iter().find(|e| e.id == next.id) {
                if cur.external_id.is_some() {
                    next.external_source = cur.external_source.clone();
                    next.external_id = cur.external_id.clone();
                }
            } else if next
                .external_source
                .as_deref()
                .is_some_and(|s| s.starts_with("gcal:") || s.starts_with("icloud:"))
            {
                next.external_source = None;
                next.external_id = None;
            }
            upserts.push(next);
        }

        if self.store.apply_event_batch(&upserts, &delete_ids).is_err() {
            return;
        }

        for del_id in &delete_ids {
            self.events.retain(|e| e.id != *del_id);
            for todo in &mut self.todos {
                if todo.scheduled_event_id.as_deref() == Some(del_id.as_str()) {
                    todo.scheduled_event_id = None;
                    let _ = self.store.upsert_todo(todo);
                }
            }
            if self
                .agenda_peek
                .as_ref()
                .is_some_and(|(pid, _)| pid == del_id)
            {
                self.agenda_peek = None;
            }
            if self.draft.as_ref().and_then(|d| d.id.as_deref()) == Some(del_id.as_str()) {
                self.draft = None;
            }
            if self
                .focus_spotlight
                .as_ref()
                .is_some_and(|(sid, _, _)| sid == del_id)
            {
                self.focus_spotlight = None;
            }
        }

        for ev in &upserts {
            self.apply_event_upsert_in_mem(ev.clone());
        }
        for removed in &live_deleted {
            self.delete_event_from_google_if_connected(removed, cx);
        }
        for ev in upserts {
            self.push_event_to_google_if_connected(ev, cx);
        }
    }

    /// 删除本地日程并触发远端同步删除（优先从内存中读取已异步回填的最新 `external_source`/`external_id`）。
    fn delete_event_with_remote_sync(&mut self, ev_id: &str, fallback: &CalendarEvent, cx: &mut Context<Self>) {
        let live_ev = self
            .events
            .iter()
            .find(|e| e.id == ev_id)
            .cloned()
            .unwrap_or_else(|| fallback.clone());
        self.remove_local_event_cleanup(ev_id);
        self.delete_event_from_google_if_connected(&live_ev, cx);
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.history.pop_undo() else {
            return;
        };
        let label = action.label().to_string();
        match action {
            UndoAction::UpsertEvent { before, after, .. } => match before {
                Some(mut prev) => {
                    if let Some(cur) = self.events.iter().find(|e| e.id == prev.id) {
                        if cur.external_id.is_some() {
                            prev.external_source = cur.external_source.clone();
                            prev.external_id = cur.external_id.clone();
                        }
                    }
                    if self.store.upsert_event(&prev).is_ok() {
                        self.apply_event_upsert_in_mem(prev.clone());
                        self.push_event_to_google_if_connected(prev, cx);
                    }
                }
                None => {
                    self.delete_event_with_remote_sync(&after.id, &after, cx);
                }
            },
            UndoAction::DeleteEvent { mut removed, .. } => {
                // 远端先前已删除该事件，恢复时清空旧 external_id 以便按新事件重新推回云端
                if removed
                    .external_source
                    .as_deref()
                    .is_some_and(|s| s.starts_with("gcal:") || s.starts_with("icloud:"))
                {
                    removed.external_source = None;
                    removed.external_id = None;
                }
                if self.store.upsert_event(&removed).is_ok() {
                    self.apply_event_upsert_in_mem(removed.clone());
                    self.push_event_to_google_if_connected(removed, cx);
                }
            }
            UndoAction::ScheduleTodo {
                todo_before, event, ..
            } => {
                self.delete_event_with_remote_sync(&event.id, &event, cx);
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_before.id) {
                    *slot = todo_before.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::DeleteTodo {
                removed_todo,
                linked_event,
                ..
            } => {
                if self.store.upsert_todo(&removed_todo).is_ok() {
                    if !self.todos.iter().any(|t| t.id == removed_todo.id) {
                        self.todos.insert(0, removed_todo);
                    }
                }
                if let Some(mut ev) = linked_event {
                    if ev
                        .external_source
                        .as_deref()
                        .is_some_and(|s| s.starts_with("gcal:") || s.starts_with("icloud:"))
                    {
                        ev.external_source = None;
                        ev.external_id = None;
                    }
                    if self.store.upsert_event(&ev).is_ok() {
                        self.apply_event_upsert_in_mem(ev.clone());
                        self.push_event_to_google_if_connected(ev, cx);
                    }
                }
            }
            UndoAction::UnscheduleTodo {
                todo_before,
                mut removed_event,
                ..
            } => {
                if removed_event
                    .external_source
                    .as_deref()
                    .is_some_and(|s| s.starts_with("gcal:") || s.starts_with("icloud:"))
                {
                    removed_event.external_source = None;
                    removed_event.external_id = None;
                }
                if self.store.upsert_event(&removed_event).is_ok() {
                    self.apply_event_upsert_in_mem(removed_event.clone());
                    self.push_event_to_google_if_connected(removed_event, cx);
                }
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_before.id) {
                    *slot = todo_before.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::ConvertEventToTodo {
                removed_event,
                created_todo,
                ..
            } => {
                let _ = self.store.delete_todo(&created_todo.id);
                self.todos.retain(|t| t.id != created_todo.id);
                if self.editing_todo_id.as_deref() == Some(created_todo.id.as_str()) {
                    self.editing_todo_id = None;
                }
                if let Some(mut ev) = removed_event {
                    if ev
                        .external_source
                        .as_deref()
                        .is_some_and(|s| s.starts_with("gcal:") || s.starts_with("icloud:"))
                    {
                        ev.external_source = None;
                        ev.external_id = None;
                    }
                    if self.store.upsert_event(&ev).is_ok() {
                        self.apply_event_upsert_in_mem(ev.clone());
                        self.push_event_to_google_if_connected(ev, cx);
                    }
                }
            }
            UndoAction::CreateTodo {
                created_todo,
                linked_event,
                ..
            } => {
                let _ = self.store.delete_todo(&created_todo.id);
                self.todos.retain(|t| t.id != created_todo.id);
                if self.editing_todo_id.as_deref() == Some(created_todo.id.as_str()) {
                    self.editing_todo_id = None;
                }
                if let Some(ev) = linked_event {
                    self.delete_event_with_remote_sync(&ev.id, &ev, cx);
                }
            }
            UndoAction::CreateBatch { created, .. } => {
                for ev in created {
                    self.delete_event_with_remote_sync(&ev.id, &ev, cx);
                }
            }
            UndoAction::MutateEventSet { before, after, .. } => {
                self.apply_event_set_transition(&after, &before, cx);
            }
        }
        let txt = UiText::of(self.prefs.lang);
        let loc_label = UiText::localize_action(self.prefs.lang, &label);
        self.bump_events_rev();
        self.bump_todos_rev();
        self.note_local_data_edit(cx);
        self.flash_hint(format!("{}{loc_label}", txt.hint_undone_prefix), cx);
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.history.pop_redo() else {
            return;
        };
        let label = action.label().to_string();
        match action {
            UndoAction::UpsertEvent { mut after, .. } => {
                if let Some(cur) = self.events.iter().find(|e| e.id == after.id) {
                    if cur.external_id.is_some() {
                        after.external_source = cur.external_source.clone();
                        after.external_id = cur.external_id.clone();
                    }
                }
                if self.store.upsert_event(&after).is_ok() {
                    self.apply_event_upsert_in_mem(after.clone());
                    self.push_event_to_google_if_connected(after, cx);
                }
            }
            UndoAction::DeleteEvent { removed, .. } => {
                self.delete_event_with_remote_sync(&removed.id, &removed, cx);
            }
            UndoAction::ScheduleTodo {
                todo_after, event, ..
            } => {
                if self.store.upsert_event(&event).is_ok() {
                    self.apply_event_upsert_in_mem(event.clone());
                    self.push_event_to_google_if_connected(event, cx);
                }
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_after.id) {
                    *slot = todo_after.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::DeleteTodo {
                removed_todo,
                linked_event,
                ..
            } => {
                let _ = self.store.delete_todo(&removed_todo.id);
                self.todos.retain(|t| t.id != removed_todo.id);
                if self.editing_todo_id.as_deref() == Some(removed_todo.id.as_str()) {
                    self.editing_todo_id = None;
                }
                if let Some(ev) = linked_event {
                    self.delete_event_with_remote_sync(&ev.id, &ev, cx);
                }
            }
            UndoAction::UnscheduleTodo {
                todo_after,
                removed_event,
                ..
            } => {
                self.delete_event_with_remote_sync(&removed_event.id, &removed_event, cx);
                if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_after.id) {
                    *slot = todo_after.clone();
                    let _ = self.store.upsert_todo(slot);
                }
            }
            UndoAction::ConvertEventToTodo {
                removed_event,
                created_todo,
                ..
            } => {
                if let Some(ev) = removed_event {
                    self.delete_event_with_remote_sync(&ev.id, &ev, cx);
                }
                if self.store.upsert_todo(&created_todo).is_ok()
                    && !self.todos.iter().any(|t| t.id == created_todo.id)
                {
                    self.todos.insert(0, created_todo);
                }
            }
            UndoAction::CreateTodo {
                created_todo,
                linked_event,
                ..
            } => {
                if let Some(ev) = linked_event {
                    if self.store.upsert_event(&ev).is_ok() {
                        self.apply_event_upsert_in_mem(ev.clone());
                        self.push_event_to_google_if_connected(ev, cx);
                    }
                }
                if self.store.upsert_todo(&created_todo).is_ok()
                    && !self.todos.iter().any(|t| t.id == created_todo.id)
                {
                    self.todos.insert(0, created_todo);
                }
            }
            UndoAction::CreateBatch { created, .. } => {
                for ev in created {
                    if self.store.upsert_event(&ev).is_ok() {
                        self.apply_event_upsert_in_mem(ev.clone());
                        self.push_event_to_google_if_connected(ev, cx);
                    }
                }
            }
            UndoAction::MutateEventSet { before, after, .. } => {
                self.apply_event_set_transition(&before, &after, cx);
            }
        }
        let txt = UiText::of(self.prefs.lang);
        let loc_label = UiText::localize_action(self.prefs.lang, &label);
        self.bump_events_rev();
        self.bump_todos_rev();
        self.note_local_data_edit(cx);
        self.flash_hint(format!("{}{loc_label}", txt.hint_redone_prefix), cx);
    }

    pub(crate) fn toggle_event_completed(&mut self, event_id: &str, cx: &mut Context<Self>) {
        let mut linked_todo: Option<(String, bool)> = None;
        let mut touched = false;
        if let Some(ev) = self.events.iter_mut().find(|e| e.id == event_id) {
            ev.completed = !ev.completed;
            let _ = self.store.upsert_event(ev);
            if let Some(tid) = ev.todo_id.clone() {
                linked_todo = Some((tid, ev.completed));
            }
            self.bump_events_rev();
            touched = true;
        }
        if let Some((tid, done)) = linked_todo {
            if let Some(todo) = self.todos.iter_mut().find(|t| t.id == tid) {
                todo.completed = done;
                let _ = self.store.upsert_todo(todo);
                self.bump_todos_rev();
            }
        }
        if touched {
            self.note_local_data_edit(cx);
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
            priority: 0,
            color: self.todo_new_color,
            completed: false,
            scheduled_event_id: None,
            created_at_ms: Local::now().timestamp_millis(),
        };
        if self.store.upsert_todo(&todo).is_ok() {
            let tid = todo.id.clone();
            self.todos.insert(0, todo);
            self.bump_todos_rev();
            self.note_local_data_edit(cx);
            self.todo_arrival = Some((tid, Instant::now()));
            self.flash_hint(UiText::of(self.prefs.lang).hint_added_todo, cx);
        }
        cx.notify();
    }

    pub(crate) fn start_edit_todo(
        &mut self,
        todo_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(todo) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        self.editing_todo_id = Some(todo.id.clone());
        self.editing_todo_title_input
            .update(cx, |s, cx| s.set_value(todo.title.clone(), window, cx));
        self.editing_todo_notes_input
            .update(cx, |s, cx| s.set_value(todo.notes.clone(), window, cx));
        let focus = self.editing_todo_title_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(crate) fn commit_edit_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(todo_id) = self.editing_todo_id.take() else {
            return;
        };
        let next_title = self
            .editing_todo_title_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let next_notes = self
            .editing_todo_notes_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let mut linked_sync: Option<(String, String, String, CalendarColor, Option<NaiveDate>)> =
            None;
        if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
            if !next_title.is_empty() {
                todo.title = next_title;
            }
            todo.notes = next_notes;
            let _ = self.store.upsert_todo(todo);
            if let Some(ev_id) = todo.scheduled_event_id.clone() {
                linked_sync = Some((
                    ev_id,
                    todo.title.clone(),
                    todo.notes.clone(),
                    todo.color,
                    todo.due_date,
                ));
            }
        }
        if let Some((ev_id, title, notes, color, due_date)) = linked_sync {
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == ev_id) {
                ev.title = title;
                ev.notes = notes;
                ev.color = color;
                if let Some(d) = due_date {
                    let span = (ev.end_date - ev.start_date).num_days().max(0);
                    ev.start_date = d;
                    ev.end_date = d + Duration::days(span);
                }
                let _ = self.store.upsert_event(ev);
                let pushed = ev.clone();
                self.bump_events_rev();
                self.push_event_to_google_if_connected(pushed, cx);
            }
        }
        self.bump_todos_rev();
        self.note_local_data_edit(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn cancel_edit_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_todo_id.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn set_todo_color(
        &mut self,
        todo_id: &str,
        color: CalendarColor,
        cx: &mut Context<Self>,
    ) {
        self.todo_new_color = color;
        let mut linked_ev: Option<String> = None;
        let mut touched = false;
        if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
            todo.color = color;
            let _ = self.store.upsert_todo(todo);
            linked_ev = todo.scheduled_event_id.clone();
            self.bump_todos_rev();
            touched = true;
        }
        if let Some(ev_id) = linked_ev {
            let mut pushed = None;
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == ev_id) {
                ev.color = color;
                let _ = self.store.upsert_event(ev);
                pushed = Some(ev.clone());
                self.bump_events_rev();
            }
            if let Some(ev) = pushed {
                self.push_event_to_google_if_connected(ev, cx);
            }
        }
        if touched {
            self.note_local_data_edit(cx);
        }
        cx.notify();
    }

    pub(crate) fn set_todo_due_date(
        &mut self,
        todo_id: &str,
        due_date: Option<NaiveDate>,
        cx: &mut Context<Self>,
    ) {
        let mut linked_ev: Option<String> = None;
        let mut touched = false;
        if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
            if todo.due_date != due_date {
                todo.due_date = due_date;
                let _ = self.store.upsert_todo(todo);
                linked_ev = todo.scheduled_event_id.clone();
                self.bump_todos_rev();
                touched = true;
            }
        }
        if let (Some(ev_id), Some(d)) = (linked_ev, due_date) {
            let mut pushed = None;
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == ev_id) {
                let span = (ev.end_date - ev.start_date).num_days().max(0);
                let next_end = d + Duration::days(span);
                if ev.start_date != d || ev.end_date != next_end {
                    ev.start_date = d;
                    ev.end_date = next_end;
                    let _ = self.store.upsert_event(ev);
                    pushed = Some(ev.clone());
                    self.bump_events_rev();
                }
            }
            if let Some(ev) = pushed {
                self.push_event_to_google_if_connected(ev, cx);
            }
        }
        if touched {
            self.note_local_data_edit(cx);
        }
        cx.notify();
    }

    pub(crate) fn jump_to_scheduled_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let Some(ev_id) = self
            .todos
            .iter()
            .find(|t| t.id == todo_id)
            .and_then(|t| t.scheduled_event_id.clone())
        else {
            return;
        };
        let Some(ev) = self.events.iter().find(|e| e.id == ev_id).cloned() else {
            return;
        };
        let day = ev.start_date;
        self.selected_date = day;
        self.mini_month = NaiveDate::from_ymd_opt(day.year(), day.month(), 1).unwrap_or(day);
        self.focus_spotlight = Some((ev.id.clone(), day, Instant::now()));
        if cx.reduce_motion() {
            let spot_id = ev.id.clone();
            cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(StdDuration::from_millis(920))
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    if this
                        .focus_spotlight
                        .as_ref()
                        .is_some_and(|(id, _, _)| id == &spot_id)
                    {
                        this.focus_spotlight = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        match self.prefs.view_mode {
            ViewMode::Grid => {
                let visible = self.visible_days();
                if !visible.contains(&day) {
                    let dir = day.cmp(&self.anchor_date) as i8;
                    self.anchor_date = day;
                    self.trigger_nav_motion(dir, 1, false);
                }
                if !ev.all_day {
                    let from_y = (-f32::from(self.grid_scroll.offset().y)).max(0.0);
                    let vp_h = f32::from(self.grid_viewport_bounds.get().size.height).max(400.0);
                    let center_min = ev.start_min as f32 + ev.duration_mins() as f32 * 0.5;
                    let card_center_y = (center_min / 60.0) * self.prefs.hour_height;
                    let max_scroll = (self.prefs.hour_height
                        * self.prefs.clamped_day_end_hour() as f32
                        - vp_h)
                        .max(0.0);
                    let to_y = (card_center_y - vp_h * 0.38).clamp(0.0, max_scroll);
                    if (to_y - from_y).abs() > 2.0 {
                        self.grid_scroll_anim = Some((from_y, to_y, Instant::now()));
                    }
                }
            }
            ViewMode::Month => {
                if (day.year(), day.month()) != (self.anchor_date.year(), self.anchor_date.month()) {
                    let dir = (day.year(), day.month())
                        .cmp(&(self.anchor_date.year(), self.anchor_date.month()))
                        as i8;
                    self.anchor_date = day;
                    self.trigger_nav_motion(dir, 1, false);
                }
            }
            ViewMode::Year => {
                self.drill_to_day_grid(day, cx);
                self.focus_spotlight = Some((ev.id.clone(), day, Instant::now()));
                if !ev.all_day {
                    let from_y = (-f32::from(self.grid_scroll.offset().y)).max(0.0);
                    let vp_h = f32::from(self.grid_viewport_bounds.get().size.height).max(400.0);
                    let center_min = ev.start_min as f32 + ev.duration_mins() as f32 * 0.5;
                    let card_center_y = (center_min / 60.0) * self.prefs.hour_height;
                    let max_scroll = (self.prefs.hour_height
                        * self.prefs.clamped_day_end_hour() as f32
                        - vp_h)
                        .max(0.0);
                    let to_y = (card_center_y - vp_h * 0.38).clamp(0.0, max_scroll);
                    self.grid_scroll_anim = Some((from_y, to_y, Instant::now()));
                }
                return;
            }
            _ => {
                self.anchor_date = day;
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let mut linked_ev: Option<(String, bool)> = None;
        let mut touched = false;
        if let Some(todo) = self.todos.iter_mut().find(|t| t.id == todo_id) {
            todo.completed = !todo.completed;
            let _ = self.store.upsert_todo(todo);
            if let Some(ev_id) = todo.scheduled_event_id.clone() {
                linked_ev = Some((ev_id, todo.completed));
            }
            self.bump_todos_rev();
            touched = true;
        }
        if let Some((ev_id, done)) = linked_ev {
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == ev_id) {
                ev.completed = done;
                let _ = self.store.upsert_event(ev);
                self.bump_events_rev();
            }
        }
        if touched {
            self.note_local_data_edit(cx);
        }
        cx.notify();
    }

    /// 删除待办并级联删除关联的日历排期卡片（完整接入撤销栈，Ctrl+Z 可一并恢复）。
    pub(crate) fn delete_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let Some(removed_todo) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        if self.store.delete_todo(todo_id).is_ok() {
            self.todos.retain(|t| t.id != todo_id);
            self.bump_todos_rev();
            if self.editing_todo_id.as_deref() == Some(todo_id) {
                self.editing_todo_id = None;
            }
            let mut linked_event: Option<CalendarEvent> = None;
            if let Some(ev_id) = removed_todo.scheduled_event_id.as_deref() {
                if let Some(ev) = self.events.iter().find(|e| e.id == ev_id).cloned() {
                    if self.store.delete_event(ev_id).is_ok() {
                        self.events.retain(|e| e.id != ev_id);
                        self.bump_events_rev();
                        if self
                            .agenda_peek
                            .as_ref()
                            .is_some_and(|(pid, _)| pid == ev_id)
                        {
                            self.agenda_peek = None;
                        }
                        if self
                            .draft
                            .as_ref()
                            .and_then(|d| d.id.as_deref())
                            == Some(ev_id)
                        {
                            self.draft = None;
                        }
                        self.delete_event_from_google_if_connected(&ev, cx);
                        linked_event = Some(ev);
                    }
                }
            }
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::DeleteTodo {
                label: "删除待办",
                removed_todo,
                linked_event,
            });
            self.flash_hint(UiText::of(self.prefs.lang).hint_todo_deleted, cx);
        }
        cx.notify();
    }

    /// 将已排期待办从日历中撤回待办池（删除关联时间块并清空 `scheduled_event_id`，支持撤销）。
    pub(crate) fn unschedule_todo(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let Some(todo_before) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        let Some(ev_id) = todo_before.scheduled_event_id.clone() else {
            return;
        };
        let Some(removed_event) = self.events.iter().find(|e| e.id == ev_id).cloned() else {
            if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                slot.scheduled_event_id = None;
                let _ = self.store.upsert_todo(slot);
                self.bump_todos_rev();
            }
            cx.notify();
            return;
        };
        if self.store.delete_event(&ev_id).is_ok() {
            self.events.retain(|e| e.id != ev_id);
            self.bump_events_rev();
            if self
                .agenda_peek
                .as_ref()
                .is_some_and(|(pid, _)| pid == &ev_id)
            {
                self.agenda_peek = None;
            }
            if self
                .draft
                .as_ref()
                .and_then(|d| d.id.as_deref())
                == Some(ev_id.as_str())
            {
                self.draft = None;
            }
            let mut todo_after = todo_before.clone();
            todo_after.scheduled_event_id = None;
            let _ = self.store.upsert_todo(&todo_after);
            if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                *slot = todo_after.clone();
                self.bump_todos_rev();
            }
            self.delete_event_from_google_if_connected(&removed_event, cx);
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::UnscheduleTodo {
                label: "退回待办",
                todo_before,
                todo_after,
                removed_event,
            });
            self.todo_arrival = Some((todo_id.to_string(), Instant::now()));
            self.flash_hint(UiText::of(self.prefs.lang).hint_todo_returned, cx);
        }
        cx.notify();
    }

    /// 将日历卡片拖入待办抽屉松手时执行：
    /// - 若原卡片来自待办（`todo_id.is_some()`）：退回原待办（不重复新建）；
    /// - 若为普通非重复日程：移出日历并在待办顶部创建待办；
    /// - 若为重复日程：保留原重复系列，仅复制一条待办防误删。
    pub(crate) fn convert_event_to_todo(&mut self, ev: CalendarEvent, cx: &mut Context<Self>) {
        if let Some(tid) = ev.todo_id.as_deref() {
            if self.todos.iter().any(|t| t.id == tid) {
                self.unschedule_todo(tid, cx);
                return;
            }
        }
        let is_recurring = ev.recurrence.is_recurring();
        let created_todo = TodoItem {
            id: format!("todo-{}", uuid::Uuid::new_v4().simple()),
            title: ev.title.clone(),
            notes: ev.notes.clone(),
            due_date: Some(ev.start_date),
            priority: 0,
            color: ev.color,
            completed: ev.completed,
            scheduled_event_id: None,
            created_at_ms: Local::now().timestamp_millis(),
        };
        if self.store.upsert_todo(&created_todo).is_ok() {
            let mut removed_event = None;
            if !is_recurring && self.store.delete_event(&ev.id).is_ok() {
                self.events.retain(|e| e.id != ev.id);
                self.bump_events_rev();
                if self
                    .agenda_peek
                    .as_ref()
                    .is_some_and(|(pid, _)| pid == &ev.id)
                {
                    self.agenda_peek = None;
                }
                if self
                    .draft
                    .as_ref()
                    .and_then(|d| d.id.as_deref())
                    == Some(ev.id.as_str())
                {
                    self.draft = None;
                }
                self.delete_event_from_google_if_connected(&ev, cx);
                removed_event = Some(ev);
            }
            let new_tid = created_todo.id.clone();
            self.todos.insert(0, created_todo.clone());
            self.bump_todos_rev();
            self.note_local_data_edit(cx);
            self.todo_arrival = Some((new_tid, Instant::now()));
            self.history.push(UndoAction::ConvertEventToTodo {
                label: if is_recurring { "复制为待办" } else { "转为待办" },
                removed_event,
                created_todo,
            });
            let txt = UiText::of(self.prefs.lang);
            self.flash_hint(
                if is_recurring {
                    txt.hint_todo_copied
                } else {
                    txt.hint_todo_converted
                },
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn find_free_slot_on_day(&self, target_day: NaiveDate, preferred_start: u16) -> u16 {
        let existing =
            layout_day_timed_ext(&self.events, target_day, false, self.prefs.day_end_mins());
        let mut candidate = preferred_start.clamp(0, 22 * 60);
        while candidate + 60 <= 23 * 60 {
            let clash = existing.iter().any(|b| {
                let eff_start = match &b.kind {
                    day0_core::layout::GridBlockKind::Event { event }
                        if b.start_min == event.start_min =>
                    {
                        b.start_min.saturating_sub(event.effective_prep_mins())
                    }
                    _ => b.start_min,
                };
                eff_start < candidate + 60 && b.end_min > candidate
            });
            if !clash {
                return candidate;
            }
            candidate += 30;
        }
        preferred_start.min(22 * 60)
    }

    pub(crate) fn schedule_todo_auto(&mut self, todo_id: &str, cx: &mut Context<Self>) {
        let Some(todo) = self.todos.iter().find(|t| t.id == todo_id).cloned() else {
            return;
        };
        let target_day = todo.due_date.unwrap_or(self.selected_date);
        let preferred = if target_day == self.today {
            ((self.now_mins / 60) + 1).clamp(8, 22) * 60
        } else {
            9 * 60
        };
        let slot = self.find_free_slot_on_day(target_day, preferred);
        self.schedule_todo_at(todo_id, target_day, slot, cx);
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
        // 若待办已排期，直接重排移动原日历卡片而非创建重复副本
        if let Some(existing_id) = todo_before.scheduled_event_id.as_deref() {
            if let Some(mut existing_ev) = self.events.iter().find(|e| e.id == existing_id).cloned()
            {
                let dur = existing_ev.duration_mins();
                let day_end_mins = self.prefs.day_end_mins();
                existing_ev.start_date = target_day;
                existing_ev.end_date = target_day;
                existing_ev.all_day = false;
                existing_ev.start_min = start;
                existing_ev.end_min = (start + dur).min(day_end_mins);
                self.selected_date = target_day;
                self.commit_event_change("重排待办", existing_ev, cx);
                cx.notify();
                return;
            }
        }
        let end = (start + 60).min(self.prefs.day_end_mins());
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
        if self.store.upsert_event(&ev).is_ok() {
            let mut todo_after = todo_before.clone();
            todo_after.scheduled_event_id = Some(ev.id.clone());
            todo_after.due_date = Some(target_day);
            let _ = self.store.upsert_todo(&todo_after);
            if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo_id) {
                *slot = todo_after.clone();
            }
            self.events.push(ev.clone());
            self.bump_events_rev();
            self.bump_todos_rev();
            self.push_event_to_google_if_connected(ev.clone(), cx);
            self.note_local_data_edit(cx);
            self.history.push(UndoAction::ScheduleTodo {
                label: "排入日程",
                todo_before,
                todo_after,
                event: ev,
            });
            if self.prefs.view_mode != ViewMode::Month {
                let visible = self.visible_days();
                if !visible.contains(&target_day) {
                    self.anchor_date = target_day;
                }
            }
            self.selected_date = target_day;
            let txt = UiText::of(self.prefs.lang);
            self.flash_hint(
                format!(
                    "{}{} {}",
                    txt.hint_scheduled_prefix,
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
        self.grid_scroll_anim = None;
        self.focus_spotlight = None;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        if !matches!(session.kind, DragKind::PanDays { .. }) {
            self.wheel_pan_px = 0.0;
            self.pan_settle = None;
        }
        let need_autoscroll = session.supports_edge_autoscroll();
        self.drag = Some(session);
        if need_autoscroll {
            self.ensure_autoscroll_loop(cx);
        }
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
        let hour_h = self.rendered_hour_h.max(24.0);
        let mut pointer_mins = y_to_exact_minutes_max(local_y, hour_h, self.prefs.day_end_mins());
        if !event.recurrence.is_recurring() && display_date > event.start_date {
            pointer_mins += 24.0 * 60.0;
        }
        let min_grab = -(event.effective_prep_mins() as f32);
        let grab_offset_mins = (pointer_mins - event.start_min as f32)
            .clamp(min_grab, event.duration_mins().max(15) as f32);
        let target_start_min = event.start_min;
        let target_end_min = event.effective_end_min();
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
                    hover_todo_drawer: false,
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

    pub(crate) fn start_event_resize_prep(
        &mut self,
        event: CalendarEvent,
        display_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let target_prep_mins = event.effective_prep_mins();
        let mut session = DragSession::new(
            ev.position,
            ev.modifiers.alt,
            DragKind::ResizePrep {
                event,
                display_date,
                target_prep_mins,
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
        let target_end_min = event.effective_end_min();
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
        display_date: NaiveDate,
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
        let clicked_day = days.get(idx).copied().unwrap_or(display_date);
        let span = (event.end_date - event.start_date).num_days().max(0);
        let (grab_day_offset, target_start_date, target_end_date) =
            if event.recurrence.is_recurring() {
                (
                    (clicked_day - display_date).num_days().max(0),
                    display_date,
                    display_date + Duration::days(span),
                )
            } else {
                (
                    (clicked_day - event.start_date).num_days().max(0),
                    event.start_date,
                    event.end_date.max(event.start_date),
                )
            };
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::MoveAllDay {
                    event,
                    display_date,
                    grab_day_offset,
                    target_start_date,
                    target_end_date,
                    hover_todo_drawer: false,
                },
            ),
            cx,
        );
    }

    pub(crate) fn start_allday_resize_drag(
        &mut self,
        event_id: &str,
        display_date: NaiveDate,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(event) = self.events.iter().find(|e| e.id == event_id).cloned() else {
            return;
        };
        let span = (event.end_date - event.start_date).num_days().max(0);
        let target_end_date = if event.recurrence.is_recurring() {
            display_date + Duration::days(span)
        } else {
            event.end_date.max(event.start_date)
        };
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::ResizeAllDayRight {
                    event,
                    display_date,
                    target_end_date,
                },
            ),
            cx,
        );
    }

    pub(crate) fn start_day_header_pan(
        &mut self,
        clicked_day: NaiveDate,
        col_w: f32,
        is_screen_time: bool,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.span_menu_open = false;
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.wheel_pan_gen = self.wheel_pan_gen.wrapping_add(1);
        self.wheel_pan_px = 0.0;
        self.pan_settle = None;
        self.begin_drag(
            DragSession::new(
                ev.position,
                ev.modifiers.alt,
                DragKind::PanDays {
                    clicked_day,
                    origin_anchor: self.anchor_date,
                    origin_selected: self.selected_date,
                    col_w: col_w.max(36.0),
                    committed_steps: 0,
                    pixel_offset: 0.0,
                    is_screen_time,
                },
            ),
            cx,
        );
    }

    /// 评估当前帧水平平移像素偏移（拖拽中/触控板横滑 1:1 跟手，松手后临界阻尼平滑归零，静止 0% CPU）。
    pub(crate) fn evaluate_pan_offset(&mut self, reduce: bool, window: &mut Window) -> f32 {
        if let Some(px_off) = self.drag.as_ref().and_then(DragSession::pan_pixel_offset) {
            self.pan_settle = None;
            self.wheel_pan_px = 0.0;
            return px_off;
        }
        if self.wheel_pan_px.abs() > 0.01 {
            return self.wheel_pan_px;
        }
        let Some((x0, at)) = self.pan_settle else {
            return 0.0;
        };
        if reduce {
            self.pan_settle = None;
            return 0.0;
        }
        let t = at.elapsed().as_secs_f32().max(0.0);
        const OMEGA: f32 = 15.5;
        let x = x0 * (1.0 + OMEGA * t) * (-OMEGA * t).exp();
        if x.abs() < 0.25 || t > 0.55 {
            self.pan_settle = None;
            return 0.0;
        }
        window.request_animation_frame();
        x
    }

    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.drag.take() {
            if session.active {
                if let DragKind::PanDays {
                    origin_anchor,
                    origin_selected,
                    pixel_offset,
                    ..
                } = session.kind
                {
                    self.anchor_date = origin_anchor;
                    self.selected_date = origin_selected;
                    self.mini_month = NaiveDate::from_ymd_opt(
                        origin_anchor.year(),
                        origin_anchor.month(),
                        1,
                    )
                    .unwrap_or(origin_anchor);
                    if pixel_offset.abs() > 0.5 {
                        self.pan_settle = Some((pixel_offset, Instant::now()));
                    }
                }
            }
            self.liquid_pill.trigger_retract();
            if self.backup_runtime.pending_post_edit_sync {
                let win_handle = self.main_window_handle;
                cx.spawn(async move |weak, cx| {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.maybe_flush_pending_post_edit_sync(window, cx);
                        });
                    });
                })
                .detach();
            }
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
                            let max_scroll = (this.prefs.hour_height
                                * this.prefs.clamped_day_end_hour() as f32
                                - f32::from(vp.size.height))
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
        let hour_h = self.rendered_hour_h.max(24.0);
        let content = self.grid_content_bounds.get();
        let viewport = self.grid_viewport_bounds.get();
        let allday = self.allday_bounds.get();
        let st_can_next = self.screen_time_can_go_next();
        let hide_adjacent = self.prefs.month_adjacent_events == MonthAdjacentEvents::Hide;
        let anchor_month = self.anchor_date.month();

        let month_bounds = self.month_grid_bounds.get();
        let month_days = if self.prefs.view_mode == ViewMode::Month {
            month_grid_dates(self.anchor_date.year(), self.anchor_date.month())
        } else {
            Vec::new()
        };
        let project_month_day = |p: Point<Pixels>| -> Option<NaiveDate> {
            let mw = f32::from(month_bounds.size.width);
            let mh = f32::from(month_bounds.size.height);
            let weeks = month_days.len() / 7;
            if mw <= 10.0 || mh <= 10.0 || weeks == 0 {
                return None;
            }
            if p.x < month_bounds.origin.x
                || p.x > month_bounds.origin.x + month_bounds.size.width
                || p.y < month_bounds.origin.y
                || p.y > month_bounds.origin.y + month_bounds.size.height
            {
                return None;
            }
            let col = ((f32::from(p.x - month_bounds.origin.x) / (mw / 7.0)).floor() as isize)
                .clamp(0, 6) as usize;
            let row = ((f32::from(p.y - month_bounds.origin.y) / (mh / weeks as f32)).floor()
                as isize)
                .clamp(0, weeks.saturating_sub(1) as isize) as usize;
            let day = month_days.get(row * 7 + col).copied()?;
            if hide_adjacent && day.month() != anchor_month {
                return None;
            }
            Some(day)
        };

        let todo_open = self.prefs.todo_open;
        let todo_bounds = self.todo_drawer_bounds.get();
        let is_over_todo = |p: Point<Pixels>| -> bool {
            if !todo_open {
                return false;
            }
            let tw = f32::from(todo_bounds.size.width);
            let th = f32::from(todo_bounds.size.height);
            tw > 20.0
                && th > 20.0
                && p.x >= todo_bounds.origin.x
                && p.x <= todo_bounds.origin.x + todo_bounds.size.width
                && p.y >= todo_bounds.origin.y
                && p.y <= todo_bounds.origin.y + todo_bounds.size.height
        };
        let need_month_slot = self.prefs.view_mode == ViewMode::Month
            && matches!(
                self.drag.as_ref().map(|s| &s.kind),
                Some(DragKind::ScheduleTodo { .. })
            );
        let events_rev = self.events_rev;
        let cached_month_slot = self.month_drag_slot_cache;
        let mut next_month_slot_cache: Option<(NaiveDate, u64, u16)> = None;
        let precomputed_month_slot = if need_month_slot {
            self.drag
                .as_ref()
                .filter(|s| s.active)
                .and_then(|s| project_month_day(s.current_pos))
                .map(|day| {
                    if let Some((cd, cr, cslot)) = cached_month_slot {
                        if cd == day && cr == events_rev {
                            return (day, cslot);
                        }
                    }
                    let existing = layout_day_timed(&self.events, day, false);
                    let mut candidate = 9 * 60u16;
                    let mut chosen = 9 * 60u16;
                    while candidate + 60 <= 23 * 60 {
                        let clash = existing
                            .iter()
                            .any(|b| b.start_min < candidate + 60 && b.end_min > candidate);
                        if !clash {
                            chosen = candidate;
                            break;
                        }
                        candidate += 30;
                    }
                    next_month_slot_cache = Some((day, events_rev, chosen));
                    (day, chosen)
                })
        } else {
            None
        };

        let day_end_mins = self.prefs.day_end_mins();
        let Some(session) = &mut self.drag else {
            return;
        };
        if !session.active {
            return;
        }
        let pos = session.current_pos;
        let origin_x = f32::from(session.origin_pos.x);
        let step = session.step_mins();
        let local_x = f32::from(pos.x - content.origin.x);
        let local_y = f32::from(pos.y - content.origin.y);
        let content_w = f32::from(content.size.width);
        let mut pan_anchor_update: Option<(NaiveDate, NaiveDate)> = None;

        match &mut session.kind {
            DragKind::MoveEvent {
                event,
                display_date,
                grab_offset_mins,
                target_date,
                target_start_min,
                target_end_min,
                hover_todo_drawer,
                ..
            } => {
                *hover_todo_drawer = is_over_todo(pos);
                if !*hover_todo_drawer {
                    let col = x_to_day_index(local_x, content_w, days.len());
                    let pointer_mins = y_to_exact_minutes_max(local_y, hour_h, day_end_mins);
                    let desired_start = (pointer_mins - *grab_offset_mins).round() as i32;
                    let is_tail = !event.recurrence.is_recurring() && *display_date > event.start_date;
                    if is_tail && desired_start < 0 {
                        *target_date = days[col] - Duration::days(1);
                        let rolled_start = (24 * 60 + desired_start).max(0);
                        let (s, e) = clamp_move_range_max(
                            rolled_start,
                            event.duration_mins(),
                            step,
                            day0_core::model::MAX_DAY_END_MINS,
                        );
                        *target_start_min = s;
                        *target_end_min = e;
                    } else {
                        *target_date = days[col];
                        let max_end = day_end_mins.max(event.effective_end_min());
                        let (s, e) =
                            clamp_move_range_max(desired_start, event.duration_mins(), step, max_end);
                        *target_start_min = s;
                        *target_end_min = e;
                    }
                }
            }
            DragKind::ResizeTop {
                event,
                display_date,
                target_start_min,
            } => {
                // 跨午夜次日尾段不改前一日开始时刻，防止把短跨夜事件拉伸成 25 小时
                let is_tail = !event.recurrence.is_recurring() && *display_date > event.start_date;
                if !is_tail {
                    let raw = y_to_minutes_max(local_y, hour_h, step, day_end_mins);
                    *target_start_min = compute_resize_top(event.effective_end_min(), raw);
                }
            }
            DragKind::ResizePrep {
                event,
                target_prep_mins,
                ..
            } => {
                let raw = y_to_minutes_max(local_y, hour_h, step, day_end_mins);
                let max_prep = MAX_PREP_MINS.min(event.start_min);
                *target_prep_mins = event.start_min.saturating_sub(raw).min(max_prep);
            }
            DragKind::ResizeBottom {
                event,
                display_date,
                target_end_min,
            } => {
                let raw = y_to_minutes_max(local_y, hour_h, step, day_end_mins);
                let is_tail = !event.recurrence.is_recurring() && *display_date > event.start_date;
                if is_tail {
                    let eff_raw = (24 * 60 + raw).min(day0_core::model::MAX_DAY_END_MINS);
                    *target_end_min = compute_resize_bottom_max(
                        event.start_min,
                        eff_raw,
                        day0_core::model::MAX_DAY_END_MINS,
                    );
                } else {
                    let max_end = day_end_mins.max(event.effective_end_min());
                    *target_end_min = compute_resize_bottom_max(event.start_min, raw, max_end);
                }
            }
            DragKind::CreateTimed { current_min, .. } => {
                *current_min = y_to_minutes_max(local_y, hour_h, step, day_end_mins);
            }
            DragKind::MoveAllDay {
                event,
                grab_day_offset,
                target_start_date,
                target_end_date,
                hover_todo_drawer,
                ..
            } => {
                *hover_todo_drawer = is_over_todo(pos);
                if !*hover_todo_drawer {
                    let ax = f32::from(pos.x - allday.origin.x);
                    let col = x_to_day_index(ax, f32::from(allday.size.width), days.len());
                    let span = (event.end_date - event.start_date).num_days().max(0);
                    let next_start = days[col] - Duration::days(*grab_day_offset);
                    *target_start_date = next_start;
                    *target_end_date = next_start + Duration::days(span);
                }
            }
            DragKind::ResizeAllDayRight {
                event,
                display_date,
                target_end_date,
            } => {
                let ax = f32::from(pos.x - allday.origin.x);
                let col = x_to_day_index(ax, f32::from(allday.size.width), days.len());
                let base_start = if event.recurrence.is_recurring() {
                    *display_date
                } else {
                    event.start_date
                };
                *target_end_date = compute_allday_span_resize(base_start, days[col]);
            }
            DragKind::MoveMonthEvent {
                target_date,
                hover_todo_drawer,
                ..
            } => {
                *hover_todo_drawer = is_over_todo(pos);
                *target_date = if *hover_todo_drawer {
                    None
                } else {
                    project_month_day(pos)
                };
            }
            DragKind::ScheduleTodo { hover_slot, .. } => {
                if self.prefs.view_mode == ViewMode::Month {
                    *hover_slot = precomputed_month_slot;
                } else {
                    let inside_grid = pos.x >= content.origin.x
                        && pos.x <= content.origin.x + content.size.width
                        && pos.y >= viewport.origin.y
                        && pos.y <= viewport.origin.y + viewport.size.height;
                    if inside_grid && self.prefs.view_mode == ViewMode::Grid {
                        let col = x_to_day_index(local_x, content_w, days.len());
                        let start = y_to_minutes_max(local_y, hour_h, step, day_end_mins).min(23 * 60);
                        *hover_slot = Some((days[col], start));
                    } else {
                        *hover_slot = None;
                    }
                }
            }
            DragKind::PanDays {
                origin_anchor,
                origin_selected,
                col_w,
                committed_steps,
                pixel_offset,
                is_screen_time,
                ..
            } => {
                let dx = f32::from(pos.x) - origin_x;
                let cw = (*col_w).max(36.0);
                if *is_screen_time {
                    // 屏幕时间周视图：已达本周时向左拖（看未来）施加柔和橡皮筋阻尼
                    *pixel_offset = if dx < 0.0 && !st_can_next {
                        let adx = -dx;
                        -(adx * 0.28 / (1.0 + adx / (cw * 1.6)))
                    } else {
                        dx.clamp(-cw * 2.2, cw * 2.2)
                    };
                } else {
                    // 网格模式：无限 1:1 像素连续平移，每跨一整列无缝提交一天零跳变
                    let raw_steps = (-dx / cw).trunc() as i64;
                    let rem = dx + (raw_steps as f32) * cw;
                    if raw_steps != *committed_steps {
                        *committed_steps = raw_steps;
                        pan_anchor_update = Some((
                            *origin_anchor + Duration::days(raw_steps),
                            *origin_selected + Duration::days(raw_steps),
                        ));
                    }
                    *pixel_offset = rem;
                }
            }
        }
        if let Some(c) = next_month_slot_cache {
            self.month_drag_slot_cache = Some(c);
        }
        if let Some((next_anchor, next_sel)) = pan_anchor_update {
            self.anchor_date = next_anchor;
            self.selected_date = next_sel;
            self.mini_month =
                NaiveDate::from_ymd_opt(next_anchor.year(), next_anchor.month(), 1)
                    .unwrap_or(next_anchor);
        }
    }

    fn drag_snap_signature(session: &DragSession) -> Option<(i32, i32, i32, bool)> {
        match &session.kind {
            DragKind::MoveEvent {
                target_date,
                target_start_min,
                target_end_min,
                hover_todo_drawer,
                ..
            } if !*hover_todo_drawer => Some((
                target_date.num_days_from_ce(),
                *target_start_min as i32,
                *target_end_min as i32,
                false,
            )),
            DragKind::ResizeTop {
                target_start_min, ..
            } => Some((*target_start_min as i32, 0, 0, false)),
            DragKind::ResizePrep {
                target_prep_mins, ..
            } => Some((*target_prep_mins as i32, 0, 0, false)),
            DragKind::ResizeBottom { target_end_min, .. } => {
                Some((*target_end_min as i32, 0, 0, false))
            }
            DragKind::CreateTimed { current_min, .. } => Some((*current_min as i32, 0, 0, false)),
            DragKind::MoveAllDay {
                target_start_date,
                target_end_date,
                hover_todo_drawer,
                ..
            } if !*hover_todo_drawer => Some((
                target_start_date.num_days_from_ce(),
                target_end_date.num_days_from_ce(),
                0,
                false,
            )),
            DragKind::ResizeAllDayRight {
                target_end_date, ..
            } => Some((target_end_date.num_days_from_ce(), 0, 0, false)),
            _ => None,
        }
    }

    fn on_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &mut self.drag else {
            return;
        };
        if !ev.dragging() {
            if let Some(dropped) = self.drag.take() {
                if dropped.active {
                    if let DragKind::PanDays { pixel_offset, .. } = dropped.kind {
                        if pixel_offset.abs() > 0.5 {
                            self.pan_settle = Some((pixel_offset, Instant::now()));
                        }
                    }
                }
            }
            self.liquid_pill.trigger_retract();
            self.maybe_flush_pending_post_edit_sync(window, cx);
            cx.notify();
            return;
        }
        let was_active = session.active;
        let prev_sig = if was_active {
            Self::drag_snap_signature(session)
        } else {
            None
        };
        session.update_pointer(ev.position, ev.modifiers.alt);
        let is_active = session.active;
        let start_autoscroll = !was_active && is_active && session.supports_edge_autoscroll();
        if is_active {
            self.reproject_drag_target();
            if start_autoscroll {
                self.ensure_autoscroll_loop(cx);
            }
            let next_sig = self.drag.as_ref().and_then(Self::drag_snap_signature);
            if !was_active || prev_sig.is_none() || next_sig.is_none() || prev_sig != next_sig {
                cx.notify();
            }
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
            // 未超过 4px 死区：卡片本体单击 → 贴靠卡片旁弹出轻浮层编辑；星期行单击 → 选中/钻入该日
            match session.kind {
                DragKind::MoveEvent {
                    event,
                    display_date,
                    ..
                }
                | DragKind::MoveAllDay {
                    event,
                    display_date,
                    ..
                } => {
                    self.open_edit_event_on(
                        &event.id,
                        Some(display_date),
                        Some(ev.position),
                        window,
                        cx,
                    );
                }
                DragKind::MoveMonthEvent {
                    event, origin_date, ..
                } => {
                    self.open_edit_event_on(
                        &event.id,
                        Some(origin_date),
                        Some(ev.position),
                        window,
                        cx,
                    );
                }
                DragKind::ScheduleTodo { todo, .. } => {
                    if !todo.completed {
                        if todo.scheduled_event_id.is_some() {
                            self.jump_to_scheduled_todo(&todo.id, cx);
                        } else {
                            self.start_edit_todo(&todo.id, window, cx);
                        }
                    }
                }
                DragKind::PanDays {
                    clicked_day,
                    is_screen_time,
                    ..
                } => {
                    if is_screen_time {
                        if clicked_day <= self.today {
                            self.jump_to_screen_time_day(clicked_day, cx);
                        }
                    } else {
                        self.selected_date = clicked_day;
                        cx.notify();
                    }
                }
                _ => cx.notify(),
            }
            self.maybe_flush_pending_post_edit_sync(window, cx);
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
                hover_todo_drawer,
                ..
            } => {
                if hover_todo_drawer {
                    self.convert_event_to_todo(event, cx);
                } else {
                    let delta_days = (target_date - display_date).num_days();
                    let date_changed = if event.recurrence.is_recurring() {
                        delta_days != 0
                    } else {
                        event.start_date != target_date || event.end_date != target_date
                    };
                    if date_changed
                        || event.start_min != target_start_min
                        || event.effective_end_min() != target_end_min
                    {
                        if event.recurrence.is_recurring() {
                            let master = self
                                .events
                                .iter()
                                .find(|e| e.id == event.id)
                                .cloned()
                                .unwrap_or_else(|| event.clone());
                            event.start_date = target_date;
                            event.end_date = target_date;
                            event.start_min = target_start_min;
                            event.end_min = target_end_min;
                            self.pending_recurring_action = Some(PendingRecurringAction::new(
                                &master,
                                display_date,
                                RecurringMutationOp::Update { event },
                                "移动日程",
                            ));
                            window.focus(&self.focus_handle, cx);
                        } else {
                            event.start_date = target_date;
                            event.end_date = target_date;
                            event.start_min = target_start_min;
                            event.end_min = target_end_min;
                            self.last_dragged_event_id = Some(event.id.clone());
                            self.commit_event_change("移动日程", event, cx);
                        }
                    }
                }
            }
            DragKind::ResizeTop {
                mut event,
                display_date,
                target_start_min,
            } => {
                if event.start_min != target_start_min {
                    if !event.all_day
                        && event.end_date == event.start_date + Duration::days(1)
                        && event.end_min <= 4 * 60
                    {
                        event.end_min = event.effective_end_min();
                        event.end_date = event.start_date;
                    }
                    event.start_min = target_start_min;
                    if event.recurrence.is_recurring() {
                        let master = self
                            .events
                            .iter()
                            .find(|e| e.id == event.id)
                            .cloned()
                            .unwrap_or_else(|| event.clone());
                        event.start_date = display_date;
                        event.end_date = display_date;
                        self.pending_recurring_action = Some(PendingRecurringAction::new(
                            &master,
                            display_date,
                            RecurringMutationOp::Update { event },
                            "调整时长",
                        ));
                        window.focus(&self.focus_handle, cx);
                    } else {
                        self.last_dragged_event_id = Some(event.id.clone());
                        self.commit_event_change("调整时长", event, cx);
                    }
                }
            }
            DragKind::ResizePrep {
                mut event,
                display_date,
                target_prep_mins,
            } => {
                if event.prep_mins != target_prep_mins {
                    event.prep_mins = target_prep_mins;
                    if target_prep_mins == 0 {
                        event.prep_kind = PrepKind::None;
                    } else if !event.prep_kind.is_active() {
                        event.prep_kind = PrepKind::Prep;
                    }
                    if event.recurrence.is_recurring() {
                        let master = self
                            .events
                            .iter()
                            .find(|e| e.id == event.id)
                            .cloned()
                            .unwrap_or_else(|| event.clone());
                        event.start_date = display_date;
                        event.end_date = display_date;
                        self.pending_recurring_action = Some(PendingRecurringAction::new(
                            &master,
                            display_date,
                            RecurringMutationOp::Update { event },
                            "调整提前准备",
                        ));
                        window.focus(&self.focus_handle, cx);
                    } else {
                        self.last_dragged_event_id = Some(event.id.clone());
                        self.commit_event_change("调整提前准备", event, cx);
                    }
                }
            }
            DragKind::ResizeBottom {
                mut event,
                display_date,
                target_end_min,
            } => {
                if event.effective_end_min() != target_end_min {
                    if !event.all_day && event.end_date > event.start_date {
                        event.end_date = event.start_date;
                    }
                    event.end_min = target_end_min;
                    if event.recurrence.is_recurring() {
                        let master = self
                            .events
                            .iter()
                            .find(|e| e.id == event.id)
                            .cloned()
                            .unwrap_or_else(|| event.clone());
                        event.start_date = display_date;
                        event.end_date = display_date;
                        self.pending_recurring_action = Some(PendingRecurringAction::new(
                            &master,
                            display_date,
                            RecurringMutationOp::Update { event },
                            "调整时长",
                        ));
                        window.focus(&self.focus_handle, cx);
                    } else {
                        self.last_dragged_event_id = Some(event.id.clone());
                        self.commit_event_change("调整时长", event, cx);
                    }
                }
            }
            DragKind::CreateTimed {
                date,
                anchor_min,
                current_min,
            } => {
                let (s, e) = compute_drag_create_range_max(
                    anchor_min,
                    current_min,
                    step,
                    self.prefs.day_end_mins(),
                );
                self.open_new_event(date, s, e, Some(ev.position), window, cx);
            }
            DragKind::MoveAllDay {
                mut event,
                display_date,
                target_start_date,
                target_end_date,
                hover_todo_drawer,
                ..
            } => {
                if hover_todo_drawer {
                    self.convert_event_to_todo(event, cx);
                } else if event.recurrence.is_recurring() {
                    if target_start_date != display_date {
                        let master = self
                            .events
                            .iter()
                            .find(|e| e.id == event.id)
                            .cloned()
                            .unwrap_or_else(|| event.clone());
                        let span = (target_end_date - target_start_date).num_days().max(0);
                        event.start_date = target_start_date;
                        event.end_date = target_start_date + Duration::days(span);
                        self.pending_recurring_action = Some(PendingRecurringAction::new(
                            &master,
                            display_date,
                            RecurringMutationOp::Update { event },
                            "移动全天日程",
                        ));
                        window.focus(&self.focus_handle, cx);
                    }
                } else if event.start_date != target_start_date || event.end_date != target_end_date
                {
                    event.start_date = target_start_date;
                    event.end_date = target_end_date;
                    self.commit_event_change("移动全天日程", event, cx);
                }
            }
            DragKind::ResizeAllDayRight {
                mut event,
                display_date,
                target_end_date,
            } => {
                if event.recurrence.is_recurring() {
                    let span = (event.end_date - event.start_date).num_days().max(0);
                    let orig_occ_end = display_date + Duration::days(span);
                    if target_end_date != orig_occ_end {
                        let master = self
                            .events
                            .iter()
                            .find(|e| e.id == event.id)
                            .cloned()
                            .unwrap_or_else(|| event.clone());
                        event.start_date = display_date;
                        event.end_date = target_end_date.max(display_date);
                        self.pending_recurring_action = Some(PendingRecurringAction::new(
                            &master,
                            display_date,
                            RecurringMutationOp::Update { event },
                            "调整跨天长度",
                        ));
                        window.focus(&self.focus_handle, cx);
                    }
                } else if event.end_date != target_end_date {
                    event.end_date = target_end_date;
                    self.commit_event_change("调整跨天长度", event, cx);
                }
            }
            DragKind::MoveMonthEvent {
                mut event,
                origin_date,
                target_date,
                hover_todo_drawer,
            } => {
                if hover_todo_drawer {
                    self.convert_event_to_todo(event, cx);
                } else if let Some(td) = target_date {
                    let delta_days = (td - origin_date).num_days();
                    if delta_days != 0 {
                        if event.recurrence.is_recurring() {
                            let master = self
                                .events
                                .iter()
                                .find(|e| e.id == event.id)
                                .cloned()
                                .unwrap_or_else(|| event.clone());
                            let span = (event.end_date - event.start_date).num_days().max(0);
                            event.start_date = td;
                            event.end_date = td + Duration::days(span);
                            self.selected_date = td;
                            self.pending_recurring_action = Some(PendingRecurringAction::new(
                                &master,
                                origin_date,
                                RecurringMutationOp::Update { event },
                                "移动日程",
                            ));
                            window.focus(&self.focus_handle, cx);
                        } else {
                            event.start_date += Duration::days(delta_days);
                            event.end_date += Duration::days(delta_days);
                            self.selected_date = td;
                            self.last_dragged_event_id = Some(event.id.clone());
                            self.commit_event_change("移动日程", event, cx);
                        }
                    }
                }
            }
            DragKind::ScheduleTodo { todo, hover_slot } => {
                if let Some((day, start_min)) = hover_slot {
                    self.schedule_todo_at(&todo.id, day, start_min, cx);
                }
            }
            DragKind::PanDays {
                col_w,
                pixel_offset,
                is_screen_time,
                ..
            } => {
                let cw = col_w.max(36.0);
                if is_screen_time {
                    if pixel_offset > cw * 0.75 {
                        self.shift_window(-1, cx);
                        self.pan_settle = Some((-cw * 0.9, Instant::now()));
                    } else if pixel_offset < -cw * 0.75 && self.screen_time_can_go_next() {
                        self.shift_window(1, cx);
                        self.pan_settle = Some((cw * 0.9, Instant::now()));
                    } else if pixel_offset.abs() > 0.5 {
                        self.pan_settle = Some((pixel_offset, Instant::now()));
                    }
                } else {
                    let snap_thresh = cw * 0.34;
                    let settle_from = if pixel_offset < -snap_thresh {
                        self.anchor_date += Duration::days(1);
                        self.selected_date += Duration::days(1);
                        pixel_offset + cw
                    } else if pixel_offset > snap_thresh {
                        self.anchor_date -= Duration::days(1);
                        self.selected_date -= Duration::days(1);
                        pixel_offset - cw
                    } else {
                        pixel_offset
                    };
                    self.mini_month = NaiveDate::from_ymd_opt(
                        self.anchor_date.year(),
                        self.anchor_date.month(),
                        1,
                    )
                    .unwrap_or(self.anchor_date);
                    if settle_from.abs() > 0.5 {
                        self.pan_settle = Some((settle_from, Instant::now()));
                    }
                    if self.nl_mode != NlMode::Idle {
                        self.refresh_nl_solver(cx);
                    }
                }
            }
        }
        self.maybe_flush_pending_post_edit_sync(window, cx);
        cx.notify();
    }

    // ───────────────────────── 键盘快捷键 ─────────────────────────

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.onboarding_open {
            match ev.keystroke.key.as_str() {
                "escape" => self.finish_onboarding(cx),
                "enter" | "right" => {
                    if self.onboarding_step + 1 < crate::ui::onboarding::ONBOARDING_STEP_COUNT {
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
        if self.pending_recurring_action.is_some() {
            match ev.keystroke.key.as_str() {
                "escape" => self.dismiss_recurring_scope_sheet(window, cx),
                "up" | "backtab" => {
                    if let Some(p) = self.pending_recurring_action.as_mut() {
                        p.move_focus(-1);
                        cx.notify();
                    }
                }
                "down" => {
                    if let Some(p) = self.pending_recurring_action.as_mut() {
                        p.move_focus(1);
                        cx.notify();
                    }
                }
                "tab" => {
                    if let Some(p) = self.pending_recurring_action.as_mut() {
                        let delta = if ev.keystroke.modifiers.shift { -1 } else { 1 };
                        p.move_focus(delta);
                        cx.notify();
                    }
                }
                "enter" | "space" => {
                    let chosen = self
                        .pending_recurring_action
                        .as_ref()
                        .and_then(|p| p.focused_scope());
                    if let Some(scope) = chosen {
                        self.apply_recurring_mutation_scope(scope, window, cx);
                    } else {
                        self.dismiss_recurring_scope_sheet(window, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        if ev.keystroke.key == "escape" {
            if self.event_context_menu.take().is_some() {
                cx.notify();
                return;
            }
            if self.drag.is_some() {
                self.cancel_drag(cx);
                self.flash_hint(UiText::of(self.prefs.lang).hint_drag_cancelled, cx);
                return;
            }
            if self.nl_mode == NlMode::Composing {
                self.close_nl_composer(window, cx);
                return;
            }
            if let Some(d) = self.draft.as_mut() {
                if d.rec_menu_open {
                    d.rec_menu_open = false;
                    cx.notify();
                    return;
                }
            }
            if self.draft.is_some() {
                self.close_draft(window, cx);
                return;
            }
            if self.is_conflict_sheet_open() {
                self.close_conflict_sheet(window, cx);
                return;
            }
            if self.updater.modal_open {
                self.close_update_modal(cx);
                return;
            }
            if self.prefs_window_open {
                self.close_settings_window(window, cx);
                return;
            }
            if self.view_menu_sub.take().is_some() {
                cx.notify();
                return;
            }
            if self.view_menu_open {
                self.close_view_menu(cx);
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
            if self.day_marker.take().is_some() {
                cx.notify();
                return;
            }
            if self.day_peek.take().is_some() {
                cx.notify();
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
            if self.nl_mode != NlMode::Idle {
                self.close_nl_composer(window, cx);
                return;
            }
            if self.editing_todo_id.is_some() {
                self.cancel_edit_todo(window, cx);
                return;
            }
            if self.agenda_peek.take().is_some() {
                cx.notify();
                return;
            }
        }

        if self.drag.is_some() {
            return;
        }

        if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
            && ev.keystroke.key == ","
            && !(self.updater.modal_open
                || self.is_conflict_sheet_open()
                || self.draft.is_some()
                || self.nl_mode == NlMode::Composing)
        {
            if self.prefs_window_open {
                self.close_settings_window(window, cx);
            } else {
                self.open_settings_window(window, cx);
            }
            return;
        }

        let modal_blocking = self.updater.modal_open
            || self.is_conflict_sheet_open()
            || self.pending_recurring_action.is_some()
            || self.event_context_menu.is_some()
            || self.prefs_window_open
            || self.settings_open
            || self.view_menu_open
            || self.lang_reel_open
            || self.day_peek.is_some()
            || self.day_marker.is_some()
            || self.span_menu_open
            || self.screen_time.inspected.is_some()
            || self.screen_time.bucket_menu_open;
        if modal_blocking {
            return;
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
            || self.todo_input.read(cx).focus_handle(cx).is_focused(window)
            || self
                .editing_todo_title_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .editing_todo_notes_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .weather_city_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .gcal_client_id_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .gcal_client_secret_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .ics_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .ics_url_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .icloud_apple_id_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .icloud_app_password_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .backup_server_url_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .backup_server_token_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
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

        if ev.keystroke.modifiers.alt || ev.keystroke.modifiers.shift {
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
                if !self.prefs.sidebar_open {
                    self.close_view_menu(cx);
                }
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
            "m" if self.prefs.view_mode != ViewMode::ScreenTime => {
                self.set_view_mode(ViewMode::Month, cx);
            }
            "y" if self.prefs.view_mode != ViewMode::ScreenTime => {
                self.set_view_mode(ViewMode::Year, cx);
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
        left_w: f32,
        right_w: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pending_todos = self.todos.iter().filter(|t| !t.completed).count();
        let is_glass = self.is_glass();

        if is_glass {
            let dark = self.prefs.dark_mode;
            let g = pal.glass(dark);
            let can_undo = self.history.can_undo();
            let can_redo = self.history.can_redo();
            let sidebar_cap_open = left_w > 0.5;
            let todo_cap_open = right_w > 0.5;
            let glass_circle = |id: &'static str,
                                icon: IconName,
                                active: bool,
                                icon_color: gpui::Hsla| {
                div()
                    .id(id)
                    .w(px(31.0))
                    .h(px(31.0))
                    .rounded(px(999.0))
                    .bg(if active { g.pill_track } else { g.button_bg })
                    .border_1()
                    .border_color(g.border)
                    .shadow(glass_capsule_shadows(&g))
                    .hover(move |s| s.bg(g.button_hover))
                    .active(|s| s.opacity(0.84))
                    .cursor_pointer()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.prevent_default();
                    })
                    .child(Icon::new(icon).size(px(14.5)).text_color(if active {
                        pal.text_primary
                    } else {
                        icon_color
                    }))
            };

            let drawer_cap_bg = if win_supports_native_mica() {
                g.drawer_bg
            } else {
                g.drawer_opaque_bg
            };
            // 参考图 1:1 结构：背景层严格按 left_w | flex_1 | right_w 分区（左/右与下方侧栏零接缝，中区纯净亮白）
            return div()
                .relative()
                .w_full()
                .h(px(46.0))
                .flex_shrink_0()
                .child(
                    h_flex()
                        .absolute()
                        .inset_0()
                        .when(sidebar_cap_open, |row| {
                            row.child(
                                div()
                                    .w(px(left_w))
                                    .h_full()
                                    .flex_shrink_0()
                                    .bg(drawer_cap_bg)
                                    .border_r_1()
                                    .border_color(g.border),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .bg(pal.bg_window)
                                .border_b_1()
                                .border_color(pal.grid_line),
                        )
                        .when(todo_cap_open, |row| {
                            row.child(
                                div()
                                    .w(px(right_w))
                                    .h_full()
                                    .flex_shrink_0()
                                    .bg(drawer_cap_bg)
                                    .border_l_1()
                                    .border_color(g.border),
                            )
                        }),
                )
                .child(
                    TitleBar::new()
                        .h(px(46.0))
                        .pl_0()
                        .bg(gpui::transparent_black())
                        .border_color(gpui::transparent_black())
                        .child(
                            h_flex()
                                .w_full()
                                .h_full()
                                .items_center()
                                // 1. 左侧通顶玻璃侧栏顶盖按钮区
                                .when(sidebar_cap_open, |row| {
                                    row.child(
                                        h_flex()
                                            .w(px(left_w))
                                            .h_full()
                                            .flex_shrink_0()
                                            .px_3()
                                            .gap_2()
                                            .items_center()
                                            .overflow_hidden()
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .occlude()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, window, _| {
                                                            window.prevent_default();
                                                        },
                                                    )
                                                    .child(
                                                        glass_circle(
                                                            "toggle-left-sidebar-cap",
                                                            IconName::PanelLeft,
                                                            false,
                                                            pal.text_primary,
                                                        )
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.prefs.sidebar_open =
                                                                !this.prefs.sidebar_open;
                                                            this.store.save_prefs(&this.prefs);
                                                            cx.notify();
                                                        })),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap(px(5.5))
                                                    .child(
                                                        img(APP_ICON_ASSET)
                                                            .w(px(17.0))
                                                            .h(px(17.0))
                                                            .flex_shrink_0(),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(pal.text_primary)
                                                            .child("Day0"),
                                                    ),
                                            ),
                                    )
                                })
                                // 2. 主区纯白顶栏按钮区（左上独立圆玻璃 `+`，右上独立圆玻璃 `👁 / 待办 / 设置`）
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .px_3p5()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .occlude()
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, window, _| {
                                                                window.prevent_default();
                                                            },
                                                        )
                                                        .when(!sidebar_cap_open, |r| {
                                                            r.child(
                                                                glass_circle(
                                                                    "toggle-left-sidebar",
                                                                    IconName::PanelLeft,
                                                                    false,
                                                                    pal.text_primary,
                                                                )
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.prefs.sidebar_open =
                                                                            !this.prefs
                                                                                .sidebar_open;
                                                                        this.store
                                                                            .save_prefs(&this.prefs);
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            )
                                                        })
                                                        .child(
                                                            glass_circle(
                                                                "quick-create-event",
                                                                IconName::Plus,
                                                                self.nl_mode == NlMode::Composing,
                                                                pal.text_primary,
                                                            )
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    if this.nl_mode
                                                                        == NlMode::Composing
                                                                    {
                                                                        this.close_nl_composer(
                                                                            window, cx,
                                                                        );
                                                                    } else {
                                                                        this.open_nl_composer(
                                                                            window, cx,
                                                                        );
                                                                    }
                                                                },
                                                            )),
                                                        )
                                                        .when(can_undo || can_redo, |el| {
                                                            el.child(
                                                                h_flex()
                                                                    .h(px(31.0))
                                                                    .rounded(px(999.0))
                                                                    .bg(g.button_bg)
                                                                    .border_1()
                                                                    .border_color(g.border)
                                                                    .shadow(glass_capsule_shadows(
                                                                        &g,
                                                                    ))
                                                                    .overflow_hidden()
                                                                    .items_center()
                                                                    .occlude()
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        |_, window, _| {
                                                                            window
                                                                                .prevent_default();
                                                                        },
                                                                    )
                                                                    .when(can_undo, |row| {
                                                                        row.child(
                                                                            div()
                                                                                .id("toolbar-undo")
                                                                                .w(px(30.0))
                                                                                .h_full()
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .cursor_pointer()
                                                                                .hover(move |s| {
                                                                                    s.bg(
                                                                                        g.row_hover,
                                                                                    )
                                                                                })
                                                                                .on_mouse_down(
                                                                                    MouseButton::Left,
                                                                                    |_,
                                                                                     window,
                                                                                     _| {
                                                                                        window
                                                                                            .prevent_default();
                                                                                    },
                                                                                )
                                                                                .on_click(
                                                                                    cx.listener(
                                                                                        |this,
                                                                                         _,
                                                                                         _,
                                                                                         cx| {
                                                                                            this.undo(cx)
                                                                                        },
                                                                                    ),
                                                                                )
                                                                                .child(
                                                                                    Icon::new(
                                                                                        IconName::Undo2,
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .text_color(
                                                                                        pal.text_primary,
                                                                                    ),
                                                                                ),
                                                                        )
                                                                    })
                                                                    .when(
                                                                        can_undo && can_redo,
                                                                        |row| {
                                                                            row.child(
                                                                                div()
                                                                                    .w(px(1.0))
                                                                                    .h(px(14.0))
                                                                                    .flex_shrink_0()
                                                                                    .bg(g.divider),
                                                                            )
                                                                        },
                                                                    )
                                                                    .when(can_redo, |row| {
                                                                        row.child(
                                                                            div()
                                                                                .id("toolbar-redo")
                                                                                .w(px(30.0))
                                                                                .h_full()
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .cursor_pointer()
                                                                                .hover(move |s| {
                                                                                    s.bg(
                                                                                        g.row_hover,
                                                                                    )
                                                                                })
                                                                                .on_mouse_down(
                                                                                    MouseButton::Left,
                                                                                    |_,
                                                                                     window,
                                                                                     _| {
                                                                                        window
                                                                                            .prevent_default();
                                                                                    },
                                                                                )
                                                                                .on_click(
                                                                                    cx.listener(
                                                                                        |this,
                                                                                         _,
                                                                                         _,
                                                                                         cx| {
                                                                                            this.redo(cx)
                                                                                        },
                                                                                    ),
                                                                                )
                                                                                .child(
                                                                                    Icon::new(
                                                                                        IconName::Redo2,
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .text_color(
                                                                                        pal.text_primary,
                                                                                    ),
                                                                                ),
                                                                        )
                                                                    }),
                                                            )
                                                        }),
                                                )
                                                .when(!sidebar_cap_open, |r| {
                                                    r.child(
                                                        h_flex()
                                                            .ml_1()
                                                            .items_center()
                                                            .gap(px(5.5))
                                                            .child(
                                                                img(APP_ICON_ASSET)
                                                                    .w(px(17.0))
                                                                    .h(px(17.0))
                                                                    .flex_shrink_0(),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(pal.text_secondary)
                                                                    .child("Day0"),
                                                            ),
                                                    )
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .occlude()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    |_, window, _| {
                                                        window.prevent_default();
                                                    },
                                                )
                                                .child(
                                                    glass_circle(
                                                        "toggle-focus-mask",
                                                        if self.prefs.focus_mask {
                                                            IconName::EyeOff
                                                        } else {
                                                            IconName::Eye
                                                        },
                                                        self.prefs.focus_mask,
                                                        pal.text_primary,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.prefs.focus_mask =
                                                            !this.prefs.focus_mask;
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
                                                        .justify_center()
                                                        .when(pending_todos == 0, |el| {
                                                            el.w(px(31.0))
                                                        })
                                                        .when(pending_todos > 0, |el| {
                                                            el.px_2p5().gap_1p5()
                                                        })
                                                        .h(px(31.0))
                                                        .rounded(px(999.0))
                                                        .bg(if self.prefs.todo_open {
                                                            g.pill_track
                                                        } else {
                                                            g.button_bg
                                                        })
                                                        .border_1()
                                                        .border_color(g.border)
                                                        .shadow(glass_capsule_shadows(&g))
                                                        .hover(move |s| s.bg(g.button_hover))
                                                        .active(|s| s.opacity(0.84))
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, window, _| {
                                                                window.prevent_default();
                                                            },
                                                        )
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.prefs.todo_open =
                                                                !this.prefs.todo_open;
                                                            this.store.save_prefs(&this.prefs);
                                                            cx.notify();
                                                        }))
                                                        .child(
                                                            Icon::new(IconName::ListTodo)
                                                                .size(px(14.5))
                                                                .text_color(pal.text_primary),
                                                        )
                                                        .when(pending_todos > 0, |el| {
                                                            el.child(self.numeric_rolls.render(
                                                                "tb-todo-cnt",
                                                                &format!("{pending_todos}"),
                                                                pending_todos as i32,
                                                                11.5,
                                                                15.0,
                                                                gpui::FontWeight::MEDIUM,
                                                                pal.text_secondary,
                                                                cx.reduce_motion(),
                                                                window,
                                                            ))
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .relative()
                                                        .child(self.render_settings_trigger(
                                                            settings_open_t,
                                                            pal,
                                                            window,
                                                            cx,
                                                        ))
                                                        .when(
                                                            self.backup_runtime
                                                                .pending_conflict
                                                                .is_some(),
                                                            |el| {
                                                                el.child(
                                                                    div()
                                                                        .absolute()
                                                                        .top(px(1.5))
                                                                        .right(px(1.5))
                                                                        .w(px(6.5))
                                                                        .h(px(6.5))
                                                                        .rounded(px(999.0))
                                                                        .bg(rgb(CONFLICT_AMBER)),
                                                                )
                                                            },
                                                        ),
                                                ),
                                        ),
                                )
                                // 3. 右侧通顶玻璃待办抽屉顶盖占位（与下方抽屉对齐，扣除 Windows 3 颗 34px 窗口按钮 = 102px）
                                .when(right_w > 102.0, |row| {
                                    row.child(
                                        div()
                                            .w(px((right_w - 102.0).max(0.0)))
                                            .h_full()
                                            .flex_shrink_0(),
                                    )
                                }),
                        ),
                )
                .into_any_element();
        }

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
                            .child(
                                div()
                                    .relative()
                                    .child(self.render_settings_trigger(
                                        settings_open_t,
                                        pal,
                                        window,
                                        cx,
                                    ))
                                    .when(
                                        self.backup_runtime.pending_conflict.is_some(),
                                        |el| {
                                            el.child(
                                                div()
                                                    .absolute()
                                                    .top(px(1.5))
                                                    .right(px(1.5))
                                                    .w(px(6.5))
                                                    .h(px(6.5))
                                                    .rounded(px(999.0))
                                                    .bg(rgb(CONFLICT_AMBER)),
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_sub_header(
        &self,
        surface_x: f32,
        avail_w: f32,
        nav_kick: (f32, f32, f32, f32),
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let header_date = self.selected_date;
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let is_glass = self.is_glass();
        let g = pal.glass(self.prefs.dark_mode);
        let is_st = self.prefs.view_mode == ViewMode::ScreenTime;
        let (title_text, sub_text, date_badge) = if is_st {
            let (t, s, show_today) = self.screen_time_header_meta();
            (t, s, show_today.then_some(txt.today))
        } else if self.prefs.view_mode == ViewMode::Month {
            let y = self.anchor_date.year();
            let m = self.anchor_date.month();
            let grid_days = month_grid_dates(y, m);
            let first_wk = grid_days.first().map(|d| d.iso_week().week()).unwrap_or(1);
            let last_wk = grid_days.last().map(|d| d.iso_week().week()).unwrap_or(first_wk);
            (
                format!("{y}年{m}月"),
                UiText::month_weeks_label(lang, first_wk, last_wk),
                None,
            )
        } else if self.prefs.view_mode == ViewMode::Year {
            let y = self.anchor_date.year();
            (format!("{y}年"), String::new(), None)
        } else {
            let rel_badge = if header_date == self.today {
                Some(txt.today)
            } else if header_date == self.today - Duration::days(1) {
                Some(txt.yesterday)
            } else if header_date == self.today + Duration::days(1) {
                Some(txt.tomorrow)
            } else {
                None
            };
            (
                format!(
                    "{}年{}月{}日",
                    header_date.year(),
                    header_date.month(),
                    header_date.day()
                ),
                weekday_long(header_date, lang).to_string(),
                rel_badge,
            )
        };

        let mode_target = match self.prefs.view_mode {
            ViewMode::Grid | ViewMode::Month | ViewMode::Year => 0.0_f32,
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

        let (prev_dx, today_dy, next_dx, today_tint) = nav_kick;
        let can_go_next = !is_st || self.screen_time_can_go_next();
        let nav_hover_bg = if is_glass {
            g.row_hover
        } else {
            pal.bg_pill_active
        };
        let nav_active_bg = if is_glass {
            g.row_selected
        } else {
            pal.bg_hover
        };
        let today_label_color = if today_tint > 0.01 {
            gpui::Hsla {
                h: pal.today_badge_bg.h,
                s: pal.today_badge_bg.s * today_tint + pal.text_primary.s * (1.0 - today_tint),
                l: pal.today_badge_bg.l * today_tint + pal.text_primary.l * (1.0 - today_tint),
                a: 1.0,
            }
        } else {
            pal.text_primary
        };
        let nav_pill = h_flex()
            .flex_shrink_0()
            .h(px(28.0))
            .px(px(2.0))
            .items_center()
            .rounded(px(999.0))
            .bg(if is_glass { g.pill_track } else { pal.bg_pill })
            .border_1()
            .border_color(if is_glass { g.border } else { pal.border })
            .child(
                div()
                    .id("nav-prev")
                    .w(px(26.0))
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(nav_hover_bg))
                    .active(move |s| s.bg(nav_active_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shift_window(-1, cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .left(px(prev_dx))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .xsmall()
                                    .text_color(pal.text_secondary),
                            ),
                    ),
            )
            .when(is_glass, |el| {
                el.child(
                    div()
                        .w(px(1.0))
                        .h(px(12.0))
                        .flex_shrink_0()
                        .bg(g.divider),
                )
            })
            .child(
                div()
                    .id("nav-today")
                    .px_2p5()
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(nav_hover_bg))
                    .active(move |s| s.bg(nav_active_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.jump_today(cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .top(px(today_dy))
                            .text_xs()
                            .font_medium()
                            .text_color(today_label_color)
                            .child(txt.today),
                    ),
            )
            .when(is_glass, |el| {
                el.child(
                    div()
                        .w(px(1.0))
                        .h(px(12.0))
                        .flex_shrink_0()
                        .bg(g.divider),
                )
            })
            .child(
                div()
                    .id("nav-next")
                    .w(px(26.0))
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!can_go_next, |el| el.opacity(0.32))
                    .when(can_go_next, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(nav_hover_bg))
                            .active(move |s| s.bg(nav_active_bg))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shift_window(1, cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .left(px(next_dx))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .xsmall()
                                    .text_color(pal.text_secondary),
                            ),
                    ),
            );

        let sub_reduce = cx.reduce_motion();
        let sub_dark = self.prefs.dark_mode;
        let title_order_val: i32 = match self.prefs.view_mode {
            ViewMode::Year => self.anchor_date.year(),
            ViewMode::Month => self.anchor_date.year() * 12 + self.anchor_date.month() as i32,
            ViewMode::ScreenTime => match self.prefs.screen_time_range {
                ScreenTimeRange::Year => self.anchor_date.year(),
                ScreenTimeRange::Month => {
                    self.anchor_date.year() * 12 + self.anchor_date.month() as i32
                }
                _ => self.anchor_date.num_days_from_ce(),
            },
            _ => header_date.num_days_from_ce(),
        };
        let rolled_title = self.numeric_rolls.render(
            "header-title",
            &title_text,
            title_order_val,
            16.0,
            22.0,
            FontWeight::BOLD,
            pal.text_primary,
            sub_reduce,
            window,
        );

        h_flex()
            .relative()
            .w_full()
            .h(px(56.0))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .items_center()
            .justify_between()
            .overflow_hidden()
            .bg(if is_glass { g.chrome_bg } else { pal.bg_window })
            .when(is_glass, |el| {
                el.child(render_glass_ambient_layer(
                    surface_x,
                    34.0,
                    avail_w,
                    58.0,
                    0.0,
                    44.0,
                    if sub_dark { 0.24 } else { 0.28 },
                    &self.glass_blobs.borrow(),
                    sub_reduce,
                ))
            })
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
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .child(rolled_title),
                            )
                            .when_some(date_badge, |el, badge| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_2()
                                        .py(px(1.5))
                                        .rounded(px(999.0))
                                        .bg(if is_glass { g.button_bg } else { pal.bg_pill })
                                        .when(is_glass, |b| b.border_1().border_color(g.border))
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_secondary)
                                        .child(badge),
                                )
                            }),
                    )
                    .when(!sub_text.is_empty(), |col| {
                        col.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(pal.text_secondary)
                                .child(sub_text),
                        )
                    }),
            )
            // 顶栏中央三态分段胶囊：[ 网格 | 议程 | 屏幕时间 ]（左右均等 flex_1 保证永不偏移）
            .child({
                let st_enabled = self.prefs.screen_time_enabled;
                div()
                    .relative()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .w(px(if st_enabled { 164.0 } else { 110.0 }))
                    .h(px(28.0))
                    .p(px(2.0))
                    .rounded(px(999.0))
                    .bg(if is_glass { g.pill_track } else { pal.bg_pill })
                    .border_1()
                    .border_color(if is_glass { g.border } else { pal.border })
                    .child(
                        div()
                            .absolute()
                            .top(px(2.0))
                            .left(px(if st_enabled {
                                2.0 + mode_slide.clamp(0.0, 2.0) * 52.67
                            } else {
                                2.0 + mode_slide.clamp(0.0, 1.0) * 53.0
                            }))
                            .w(px(if st_enabled { 52.67 } else { 53.0 }))
                            .h(px(22.0))
                            .rounded(px(999.0))
                            .bg(if is_glass {
                                g.pill_thumb
                            } else {
                                pal.bg_pill_active
                            })
                            .when(is_glass, |el| el.shadow(glass_capsule_shadows(&g)))
                            .when(!is_glass, |el| el.shadow_xs()),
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
                                    .text_color(if matches!(
                                        self.prefs.view_mode,
                                        ViewMode::Grid | ViewMode::Month | ViewMode::Year
                                    ) {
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
                    .when(st_enabled, |el| {
                        el.child(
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
                                    Icon::new(IconName::Activity).xsmall().text_color(
                                        if self.prefs.view_mode == ViewMode::ScreenTime {
                                            pal.today_badge_bg
                                        } else {
                                            pal.text_muted
                                        },
                                    ),
                                ),
                        )
                    })
            })
            // 顶栏右侧模式专属控件组（与左侧同占 flex_1，保证中央三态胶囊绝对居中不跳动）
            .child(if is_st {
                let show_bucket = self.prefs.screen_time_range == ScreenTimeRange::Week;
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
                            .bg(if is_glass { g.pill_track } else { pal.bg_pill })
                            .border_1()
                            .border_color(if is_glass { g.border } else { pal.border })
                            .child(
                                div()
                                    .absolute()
                                    .top(px(2.0))
                                    .left(px(2.0 + st_range_slide.clamp(0.0, 3.0) * 39.5))
                                    .w(px(39.5))
                                    .h(px(22.0))
                                    .rounded(px(999.0))
                                    .bg(if is_glass {
                                        g.pill_thumb
                                    } else {
                                        pal.bg_pill_active
                                    })
                                    .when(is_glass, |el| el.shadow(glass_capsule_shadows(&g)))
                                    .when(!is_glass, |el| el.shadow_xs()),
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
                        row.child(self.render_st_bucket_trigger(pal, cx))
                    })
                    .child(nav_pill)
            } else {
                let compare_on = self.prefs.screen_time_enabled
                    && self.prefs.grid_compare_screen_time
                    && self.screen_time.is_connected();
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    // 网格模式专属「屏幕」分轨开关（分桶粒度已收纳至左侧栏底部「视图选项」）
                    .when(
                        self.prefs.view_mode == ViewMode::Grid && self.prefs.screen_time_enabled,
                        |el| {
                            let compare_hover_bg = if compare_on {
                                pal.today_badge_bg.alpha(if self.prefs.dark_mode {
                                    0.26
                                } else {
                                    0.18
                                })
                            } else if is_glass {
                                g.button_hover
                            } else {
                                pal.bg_hover
                            };
                            el.child(
                                div()
                                    .id("grid-compare-st-toggle")
                                    .flex_shrink_0()
                                    .h(px(28.0))
                                    .px_2p5()
                                    .rounded(px(999.0))
                                    .bg(if compare_on {
                                        pal.today_badge_bg.alpha(if self.prefs.dark_mode {
                                            0.20
                                        } else {
                                            0.12
                                        })
                                    } else if is_glass {
                                        g.pill_track
                                    } else {
                                        pal.bg_pill
                                    })
                                    .border_1()
                                    .border_color(if compare_on {
                                        pal.today_badge_bg.alpha(0.45)
                                    } else if is_glass {
                                        g.border
                                    } else {
                                        pal.border
                                    })
                                    .when(is_glass && compare_on, |pill| {
                                        pill.shadow(glass_capsule_shadows(&g))
                                    })
                                    .hover(move |s| s.bg(compare_hover_bg))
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
                        },
                    )
                    .child(nav_pill)
                    .child({
                        let reduce = cx.reduce_motion();
                        let (span_label, span_num) = match self.prefs.view_mode {
                            ViewMode::Month => (txt.pref_view_month.to_string(), 30),
                            ViewMode::Year => (txt.pref_view_year.to_string(), 365),
                            _ => (
                                UiText::span_trigger_label(lang, self.prefs.days_count),
                                self.prefs.days_count as i32,
                            ),
                        };
                        let target_trig_w =
                            (estimate_pill_width(&span_label, 12.0, 10.0) + 17.0).max(56.0);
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
                            span_num,
                            12.0,
                            16.0,
                            FontWeight::MEDIUM,
                            pal.text_primary,
                            reduce,
                            window,
                        );
                        div()
                            .id("days-span-trigger")
                            .relative()
                            .flex_shrink_0()
                            .w(px(trig_w))
                            .h(px(28.0))
                            .px_2p5()
                            .rounded(px(999.0))
                            .bg(if is_glass { g.pill_track } else { pal.bg_pill })
                            .border_1()
                            .border_color(if self.span_menu_open {
                                pal.today_badge_bg.alpha(0.55)
                            } else if is_glass {
                                g.border
                            } else {
                                pal.border
                            })
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(if is_glass {
                                    g.button_hover
                                } else {
                                    pal.bg_hover
                                })
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.span_menu_open = !this.span_menu_open;
                                this.screen_time.bucket_menu_open = false;
                                if this.span_menu_open {
                                    this.zoom_slider.update(cx, |s, cx| s.cancel_drag(cx));
                                    this.span_menu_hover = match this.prefs.view_mode {
                                        ViewMode::Month => DAY_SPAN_OPTIONS.len(),
                                        ViewMode::Year => DAY_SPAN_OPTIONS.len() + 1,
                                        _ => DAY_SPAN_OPTIONS
                                            .iter()
                                            .position(|&n| n == this.prefs.days_count)
                                            .unwrap_or(0),
                                    };
                                }
                                cx.notify();
                            }))
                            .child(self.span_btn_bounds.overlay())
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
                    .when(
                        {
                            let zoom_min_w = if self.prefs.screen_time_enabled {
                                1040.0
                            } else {
                                880.0
                            };
                            self.prefs.view_mode == ViewMode::Grid && avail_w >= zoom_min_w
                        },
                        |row| {
                            let zoom_overlay_allowed = !(self.prefs_window_open
                                || self.is_conflict_sheet_open()
                                || self.settings_open
                                || self.view_menu_open
                                || self.span_menu_open
                                || self.draft.is_some()
                                || self.nl_mode == NlMode::Composing
                                || self.onboarding_open
                                || self.updater.modal_open);
                            row.child(
                                h_flex()
                                    .flex_shrink_0()
                                    .h(px(28.0))
                                    .px_2p5()
                                    .gap_2()
                                    .items_center()
                                    .rounded(px(999.0))
                                    .bg(if is_glass { g.pill_track } else { pal.bg_pill })
                                    .border_1()
                                    .border_color(if is_glass { g.border } else { pal.border })
                                    .child(
                                        Icon::new(IconName::MoveHorizontal)
                                            .xsmall()
                                            .text_color(pal.text_muted),
                                    )
                                    .child(
                                        div().w(px(96.0)).child(
                                            Slider::new(&self.zoom_slider)
                                                .compact(true)
                                                .accent(pal.today_badge_bg)
                                                .allow_unclipped_overlay(zoom_overlay_allowed)
                                                .format_value(|v| {
                                                    let pct = (v / DEFAULT_HOUR_HEIGHT * 100.0)
                                                        .round()
                                                        as i32;
                                                    format!("{pct}%")
                                                }),
                                        ),
                                    ),
                            )
                        },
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
        let dark = self.prefs.dark_mode;
        let is_glass = self.is_glass();
        let g = pal.glass(dark);
        let txt = UiText::of(self.prefs.lang);
        let divider_extra = if self.span_menu_hover >= DAY_SPAN_OPTIONS.len() {
            9.0_f32
        } else {
            0.0_f32
        };
        let over_y = spring(
            "day0-span-menu-over",
            self.span_menu_hover as f32 * 30.0 + divider_extra,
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
        let win_w = f32::from(window.viewport_size().width).max(600.0);
        let menu_w = 108.0_f32;
        let btn_b = self.span_btn_bounds.get();
        let (card_left, card_top) = if f32::from(btn_b.size.width) > 4.0 {
            let center_x = f32::from(btn_b.origin.x) + f32::from(btn_b.size.width) * 0.5;
            let left = (center_x - menu_w * 0.5).clamp(12.0, (win_w - menu_w - 12.0).max(12.0));
            let top = f32::from(btn_b.origin.y + btn_b.size.height) + 6.0;
            (left, top)
        } else {
            ((win_w - menu_w - 16.0).max(12.0), 86.0)
        };
        let is_month = self.prefs.view_mode == ViewMode::Month;
        let is_year = self.prefs.view_mode == ViewMode::Year;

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
                    .top(px(card_top + slide_y))
                    .left(px(card_left))
                    .w(px(menu_w))
                    .p(px(5.0))
                    .rounded(px(14.0))
                    .bg(if is_glass {
                        g.popover_bg
                    } else {
                        pal.bg_elevated
                    })
                    .border_1()
                    .border_color(if is_glass { g.border } else { pal.border })
                    .when(is_glass, |el| {
                        el.shadow(glass_panel_shadows(&g))
                            .child(render_glass_ambient_layer(
                                card_left,
                                card_top,
                                menu_w,
                                268.0,
                                14.0,
                                34.0,
                                if dark { 0.30 } else { 0.34 },
                                &self.glass_blobs.borrow(),
                                reduce,
                            ))
                            .child(render_glass_top_rim(8.0, g.rim_light))
                    })
                    .when(!is_glass, |el| el.shadow_lg())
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
                                    .bg(if is_glass { g.row_hover } else { pal.bg_hover }),
                            )
                            .child(
                                v_flex()
                                    .relative()
                                    .gap(px(2.0))
                                    .children(DAY_SPAN_OPTIONS.into_iter().enumerate().map(
                                        |(idx, n)| {
                                            let active = !is_month
                                                && !is_year
                                                && self.prefs.days_count == n;
                                            let label =
                                                UiText::span_option_label(self.prefs.lang, n);
                                            div()
                                                .id(("span-opt", n))
                                                .h(px(28.0))
                                                .px_2p5()
                                                .rounded(px(8.0))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_primary)
                                                .when(self.span_menu_open, |el| {
                                                    el.cursor_pointer()
                                                        .on_mouse_move(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if this.span_menu_hover != idx {
                                                                    this.span_menu_hover = idx;
                                                                    cx.notify();
                                                                }
                                                            },
                                                        ))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.set_days_count_with_hud(
                                                                    n, true, cx,
                                                                );
                                                            },
                                                        ))
                                                })
                                                .child(label)
                                                .when(active, |el| {
                                                    el.child(
                                                        Icon::new(IconName::Check)
                                                            .size(px(12.0))
                                                            .text_color(pal.today_badge_bg),
                                                    )
                                                })
                                        },
                                    ))
                                    // 分隔线：天数网格 | 月 / 年宏观视角
                                    .child(
                                        div()
                                            .my(px(3.0))
                                            .mx_1()
                                            .h(px(1.0))
                                            .bg(if is_glass { g.divider } else { pal.border }),
                                    )
                                    .child({
                                        let m_idx = DAY_SPAN_OPTIONS.len();
                                        div()
                                            .id("span-opt-month")
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(8.0))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .when(self.span_menu_open, |el| {
                                                el.cursor_pointer()
                                                    .on_mouse_move(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if this.span_menu_hover != m_idx {
                                                                this.span_menu_hover = m_idx;
                                                                cx.notify();
                                                            }
                                                        },
                                                    ))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_view_mode(ViewMode::Month, cx);
                                                    }))
                                            })
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(txt.pref_view_month)
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(pal.text_muted)
                                                            .child("M"),
                                                    ),
                                            )
                                            .when(is_month, |el| {
                                                el.child(
                                                    Icon::new(IconName::Check)
                                                        .size(px(12.0))
                                                        .text_color(pal.today_badge_bg),
                                                )
                                            })
                                    })
                                    .child({
                                        let y_idx = DAY_SPAN_OPTIONS.len() + 1;
                                        div()
                                            .id("span-opt-year")
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(8.0))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .when(self.span_menu_open, |el| {
                                                el.cursor_pointer()
                                                    .on_mouse_move(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if this.span_menu_hover != y_idx {
                                                                this.span_menu_hover = y_idx;
                                                                cx.notify();
                                                            }
                                                        },
                                                    ))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.set_view_mode(ViewMode::Year, cx);
                                                    }))
                                            })
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(txt.pref_view_year)
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(pal.text_muted)
                                                            .child("Y"),
                                                    ),
                                            )
                                            .when(is_year, |el| {
                                                el.child(
                                                    Icon::new(IconName::Check)
                                                        .size(px(12.0))
                                                        .text_color(pal.today_badge_bg),
                                                )
                                            })
                                    }),
                            ),
                    ),
            )
    }
    /// 渲染日/周时间轴 ↔ 月视图连续空间缩放变形双层栈（仅 `spatial_morph.active` 时挂载，静止零开销）。
    fn render_spatial_morph_stack(
        &mut self,
        canvas_w: f32,
        canvas_h: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let t_raw = self.spatial_morph.t;
        let t_clamped = t_raw.clamp(0.0, 1.0);
        let dragging = self.spatial_morph.dragging;
        let mid = t_clamped > 0.01 && t_clamped < 0.99;
        let block_month = dragging || (mid && self.spatial_morph.target < 0.5);
        let block_grid = dragging || (mid && self.spatial_morph.target >= 0.5);

        let exiting_guard = |id: &'static str| {
            div()
                .id(id)
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        };

        if reduce {
            let entering_month = self.spatial_morph.target >= 0.5;
            let show_month = entering_month || t_clamped > 0.01;
            let show_grid = !entering_month || (1.0 - t_clamped) > 0.01;
            let month_layer = show_month.then(|| {
                let month_view = self.render_month_view(canvas_w, pal, window, cx);
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .opacity(t_clamped)
                    .child(month_view)
                    .when(block_month, |el| {
                        el.child(exiting_guard("morph-exiting-month-guard"))
                    })
                    .into_any_element()
            });
            let grid_layer = show_grid.then(|| {
                let grid_view = self
                    .render_calendar_grid(canvas_w.max(240.0), pal, window, cx)
                    .into_any_element();
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .opacity(1.0 - t_clamped)
                    .child(grid_view)
                    .when(block_grid, |el| {
                        el.child(exiting_guard("morph-exiting-grid-guard"))
                    })
                    .into_any_element()
            });
            let (bottom_layer, top_layer) = if entering_month {
                (grid_layer, month_layer)
            } else {
                (month_layer, grid_layer)
            };
            return div()
                .id("spatial-morph-stage")
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .h_full()
                .overflow_hidden()
                .bg(pal.bg_window)
                .on_pinch(cx.listener(Self::handle_calendar_pinch))
                .on_scroll(cx.listener(Self::handle_calendar_scroll))
                .when_some(bottom_layer, |el, layer| el.child(layer))
                .when_some(top_layer, |el, layer| el.child(layer))
                .into_any_element();
        }

        let viewport = MorphRect {
            x: 0.0,
            y: 0.0,
            w: canvas_w.max(1.0),
            h: canvas_h.max(1.0),
        };
        let focal_rect = compute_focal_rect(
            self.spatial_morph.focal_date,
            self.spatial_morph.month_year,
            self.spatial_morph.month_num,
            Weekday::Mon,
            viewport.w,
            viewport.h,
            WEEKDAY_HEADER_H,
            self.spatial_morph.grid_days_count,
        );
        let grid_rect = interpolate_rect(viewport, focal_rect, t_raw);
        let month_rect = month_underlay_rect(viewport, focal_rect, t_clamped);

        let month_op = self.spatial_morph.month_opacity();
        let grid_op = self.spatial_morph.grid_opacity();
        let show_grid_layer = grid_op > 0.01;
        let frost_alpha = self.spatial_morph.frost_veil_alpha(dark);
        let rim_vis = smoothstep(0.0, 0.14, t_clamped) * (1.0 - smoothstep(0.84, 1.0, t_clamped));
        let rim_border = if dark {
            gpui::white().alpha(0.24 * rim_vis)
        } else {
            pal.border.alpha(0.88 * rim_vis)
        };
        let top_specular = gpui::white().alpha((if dark { 0.30 } else { 0.76 }) * rim_vis);

        let month_view = self.render_month_view(month_rect.w, pal, window, cx);
        let grid_view = show_grid_layer.then(|| {
            self.render_calendar_grid(grid_rect.w.max(240.0), pal, window, cx)
                .into_any_element()
        });

        div()
            .id("spatial-morph-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .h_full()
            .overflow_hidden()
            .bg(pal.bg_window)
            .on_pinch(cx.listener(Self::handle_calendar_pinch))
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            // Layer 1: Month 全月网格底层（围绕焦点中心 1.06 → 1.00 微缩落位）
            .child(
                div()
                    .absolute()
                    .left(px(month_rect.x))
                    .top(px(month_rect.y))
                    .w(px(month_rect.w))
                    .h(px(month_rect.h))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .opacity(month_op)
                    .child(month_view)
                    .when(block_month, |el| {
                        el.child(exiting_guard("morph-exiting-month-guard"))
                    }),
            )
            // Layer 2: Liquid Glass 焦平面霜雾（t = 0.5 峰值，两端归零）
            .when(frost_alpha > 0.002, |el| {
                el.child(div().absolute().inset_0().bg(if dark {
                    pal.bg_elevated.alpha(frost_alpha)
                } else {
                    gpui::white().alpha(frost_alpha)
                }))
            })
            // Layer 3: Lead Grid 视口壳（圆角 0→12px + 1px Liquid Glass 镜面亮边）
            // 退场至月视图时由 `grid.rs` 跳过全部鼠标命中盒且不挂载 `exiting_guard`，确保下层入场月视图零死点击；
            // `grid_op <= 0.01` 时直接卸除整个前景壳，零额外绘制与命中开销。
            .when_some(grid_view, |el, grid_view| {
                el.child(
                    div()
                        .absolute()
                        .left(px(grid_rect.x))
                        .top(px(grid_rect.y))
                        .w(px(grid_rect.w))
                        .h(px(grid_rect.h))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .rounded(px(12.0 * t_clamped))
                        .when(rim_vis > 0.01, |el| {
                            el.border_1()
                                .border_color(rim_border)
                                .shadow(vec![BoxShadow {
                                    color: gpui::black()
                                        .alpha((if dark { 0.34 } else { 0.12 }) * rim_vis),
                                    offset: point(px(0.0), px(6.0 * rim_vis)),
                                    blur_radius: px(22.0 * rim_vis),
                                    spread_radius: px(0.0),
                                    inset: false,
                                }])
                        })
                        .opacity(grid_op)
                        .child(grid_view)
                        .when(rim_vis > 0.01, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(px(8.0))
                                    .right(px(8.0))
                                    .h(px(1.0))
                                    .bg(top_specular),
                            )
                        })
                        .when(dragging && block_grid, |el| {
                            el.child(exiting_guard("morph-exiting-grid-guard"))
                        }),
                )
            })
            .into_any_element()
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
        let pal = Day0Palette::for_theme(self.prefs.dark_mode, self.prefs.color_scheme);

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
        let conflict_pill_visible = self
            .backup_runtime
            .pending_conflict
            .as_ref()
            .is_some_and(|c| !c.banner_dismissed && !c.sheet_open);
        let conflict_pill_t = spring(
            "day0-conflict-pill-vis",
            if conflict_pill_visible { 1.0_f32 } else { 0.0_f32 },
            SPRING_CONTROL,
            window,
            cx,
        );
        let conflict_sheet_open_t = spring(
            "day0-conflict-sheet-open",
            if self.is_conflict_sheet_open() {
                1.0_f32
            } else {
                0.0_f32
            },
            CONFLICT_SHEET_SPRING,
            window,
            cx,
        );
        let recurring_sheet_open_t = spring(
            "day0-recurring-sheet-open",
            if self.pending_recurring_action.is_some() {
                1.0_f32
            } else {
                0.0_f32
            },
            RECURRING_SHEET_SPRING,
            window,
            cx,
        );
        let update_open_t = spring(
            "day0-update-modal-open",
            if self.updater.modal_open {
                1.0_f32
            } else {
                0.0_f32
            },
            UPDATE_MODAL_SPRING,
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
        let day_peek_open_t = spring(
            "day0-day-peek-open",
            if self.day_peek.is_some() {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_REEL,
            window,
            cx,
        );
        let day_marker_open_t = spring(
            "day0-day-marker-open",
            if self.day_marker.is_some() {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_OVER,
            window,
            cx,
        );
        let view_menu_open_t = spring(
            "day0-view-menu-open",
            if self.view_menu_open { 1.0_f32 } else { 0.0_f32 },
            SPRING_PANEL,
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
        let toast_t = spring(
            "day0-toast-vis",
            if self.status_hint_active {
                1.0_f32
            } else {
                0.0_f32
            },
            SPRING_OVER,
            window,
            cx,
        );
        if !self.status_hint_active && toast_t < 0.02 {
            self.status_hint = None;
        }

        // 维护关闭退场快照，确保各浮层平滑退场且收敛后零残留
        if self.draft.is_some() {
            self.draft_last = self.draft.clone();
        } else if popover_open <= 0.03 {
            self.draft_last = None;
        }
        if self.pending_recurring_action.is_some() {
            self.pending_recurring_last = self.pending_recurring_action.clone();
        } else if recurring_sheet_open_t <= 0.03 {
            self.pending_recurring_last = None;
        }
        if self.day_peek.is_some() {
            self.day_peek_last = self.day_peek;
        } else if day_peek_open_t <= 0.03 {
            self.day_peek_last = None;
        }
        if self.day_marker.is_some() {
            self.day_marker_last = self.day_marker;
        } else if day_marker_open_t <= 0.03 {
            self.day_marker_last = None;
        }
        if self.screen_time.inspected.is_none() && st_popover_open_t <= 0.03 {
            self.screen_time.last_inspected = None;
        }

        let is_glass = self.is_glass();
        let reduce = cx.reduce_motion();
        let now = Instant::now();
        let win_size = window.viewport_size();
        let win_w = f32::from(win_size.width);
        let win_h = f32::from(win_size.height);
        let body_h = (win_h - if is_glass { 46.0 } else { 92.0 }).max(100.0);

        let left_t = (left_w / 228.0).clamp(0.0, 1.0);
        let right_t = (right_w / 296.0).clamp(0.0, 1.0);

        let avail_w = (win_w - left_w - right_w).max(320.0);
        let mc_b = self.main_canvas_bounds.get();
        let measured_cw = f32::from(mc_b.size.width);
        let measured_ch = f32::from(mc_b.size.height);
        let canvas_w = if measured_cw > 40.0 {
            measured_cw
        } else {
            avail_w
        };
        let canvas_h = if measured_ch > 40.0 {
            measured_ch
        } else {
            (win_h - 92.0).max(160.0)
        };

        // 全屏不透明新手引导开启（且未进入收尾透出动画）时短路跳过背后隐藏主视图，消除 60–144 FPS 无用全量布局
        if self.onboarding_open && self.onboarding_closing_at.is_none() {
            let onboarding_overlay = self.render_onboarding_overlay(pal, window, cx);
            return div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(pal.bg_window)
                .text_color(pal.text_primary)
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::on_key_down))
                .when_some(onboarding_overlay, |el, ob| el.child(ob));
        }

        // 步进日↔周↔月连续空间缩放物理弹簧与落地 240ms 焦点光环（静止零 RAF）
        if self.spatial_morph.active && self.spatial_morph.step(now, reduce) {
            window.request_animation_frame();
        }
        self.spatial_morph.prune_focal_pulse(reduce, now);
        if self.spatial_morph.has_active_focal_pulse(reduce, now) {
            window.request_animation_frame();
        }

        // 先求值主画布，确保 glass_blobs 填充本帧精确卡片坐标，再构建侧栏与浮层（0 帧延迟）
        if is_glass {
            self.glass_blobs.borrow_mut().clear();
        }
        let main_view: AnyElement = if self.spatial_morph.active {
            self.render_spatial_morph_stack(canvas_w, canvas_h, pal, window, cx)
        } else {
            match self.prefs.view_mode {
                ViewMode::Grid => self
                    .render_calendar_grid(avail_w, pal, window, cx)
                    .into_any_element(),
                ViewMode::Month => self.render_month_view(avail_w, pal, window, cx),
                ViewMode::Year => self.render_year_view(avail_w, pal, window, cx),
                ViewMode::Agenda => self.render_agenda_view(pal, window, cx).into_any_element(),
                ViewMode::ScreenTime => self
                    .render_screen_time_view(avail_w, pal, window, cx)
                    .into_any_element(),
            }
        };
        let zoom_hud_overlay = self.render_zoom_hud_overlay(pal, window, cx);

        let left_panel = if left_w > 0.5 {
            Some(
                self.render_left_sidebar(pal, left_w, left_t, body_h, window, cx)
                    .into_any_element(),
            )
        } else {
            None
        };
        let right_panel = if right_w > 0.5 {
            Some(
                self.render_todo_drawer(pal, right_w, right_t, 0.0, win_w, body_h, window, cx)
                    .into_any_element(),
            )
        } else {
            None
        };

        let nav_kick = self.evaluate_nav_kick(cx.reduce_motion(), window);
        let draft_for_render = self
            .draft
            .clone()
            .or_else(|| (popover_open > 0.03).then(|| self.draft_last.clone()).flatten());
        let active_cursor = self.drag.as_ref().and_then(DragSession::active_cursor);
        let todo_ghost = self.render_floating_todo_ghost(pal, window);
        let month_drag_ghost = self.render_floating_month_drag_ghost(pal, window);
        let day_peek_popover = self.render_day_peek_popover(day_peek_open_t, pal, window, cx);
        let day_marker_popover =
            self.render_day_marker_popover(day_marker_open_t, pal, window, cx);
        let st_popover = self.render_screen_time_popover(st_popover_open_t, pal, window, cx);
        let conflict_pill = self.render_conflict_floating_pill(conflict_pill_t, pal, cx);
        let recurring_scope_sheet =
            self.render_recurring_scope_sheet(recurring_sheet_open_t, pal, cx);
        let event_ctx_menu = self.render_event_context_menu(pal, window, cx);
        let conflict_sheet =
            self.render_conflict_sheet(conflict_sheet_open_t, pal, window, cx);
        let onboarding_overlay = self.render_onboarding_overlay(pal, window, cx);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(if is_glass && win_supports_native_mica() {
                gpui::transparent_black()
            } else {
                pal.bg_window
            })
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
                        this.flash_hint(UiText::of(this.prefs.lang).hint_drag_cancelled, cx);
                    }
                }),
            )
            .child(self.render_title_bar(settings_open_t, left_w, right_w, pal, window, cx))
            .when(!is_glass, |el| {
                el.child(self.render_sub_header(0.0, win_w, nav_kick, pal, window, cx))
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .when_some(left_panel, |el, d| el.child(d))
                    .child(if is_glass {
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(pal.bg_window)
                            .child(self.render_sub_header(left_w, avail_w, nav_kick, pal, window, cx))
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_hidden()
                                    .flex()
                                    .child(main_view)
                                    .child(self.main_canvas_bounds.overlay())
                                    .when_some(zoom_hud_overlay, |el, hud| el.child(hud)),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .overflow_hidden()
                            .flex()
                            .child(main_view)
                            .child(self.main_canvas_bounds.overlay())
                            .when_some(zoom_hud_overlay, |el, hud| el.child(hud))
                            .into_any_element()
                    })
                    .when_some(right_panel, |el, d| el.child(d)),
            )
            .when_some(active_cursor, |el, c| {
                el.child(
                    div()
                        .id("day0-active-drag-layer")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor(c)
                        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                            cx.stop_propagation();
                            this.on_mouse_move(ev, window, cx);
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                                cx.stop_propagation();
                                this.on_mouse_up(ev, window, cx);
                            }),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                                cx.stop_propagation();
                                this.on_mouse_up(ev, window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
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
                |el| el.child(self.render_st_bucket_menu(st_bucket_open_t, pal, window, cx)),
            )
            .when_some(st_popover, |el, pop| el.child(pop))
            .when_some(day_peek_popover, |el, pop| el.child(pop))
            .when_some(day_marker_popover, |el, pop| el.child(pop))
            .when(self.settings_open || settings_open_t > 0.03, |el| {
                el.child(self.render_settings_menu(settings_open_t, pal, window, cx))
            })
            .when(self.view_menu_open || view_menu_open_t > 0.03, |el| {
                el.child(self.render_view_options_menu(view_menu_open_t, pal, window, cx))
            })
            .when_some(conflict_pill, |el, pill| el.child(pill))
            .when(self.prefs_window_open || prefs_open_t > 0.03, |el| {
                el.child(self.render_settings_window(prefs_open_t, pal, window, cx))
            })
            .when(self.updater.modal_open || update_open_t > 0.03, |el| {
                el.child(self.render_update_modal(update_open_t, pal, window, cx))
            })
            .when_some(todo_ghost, |el, ghost| el.child(ghost))
            .when_some(month_drag_ghost, |el, ghost| el.child(ghost))
            .when_some(draft_for_render, |el, draft| {
                el.child(self.render_event_popover(&draft, popover_open, pal, window, cx))
            })
            .when_some(event_ctx_menu, |el, menu| el.child(menu))
            .when_some(recurring_scope_sheet, |el, sheet| el.child(sheet))
            .when_some(conflict_sheet, |el, sheet| el.child(sheet))
            .when(self.nl_mode == NlMode::Picking, |el| {
                el.child(self.render_nl_picking_bar(pal, cx))
            })
            .when(
                self.nl_mode == NlMode::Composing || nl_open_t > 0.03,
                |el| el.child(self.render_nl_composer_modal(nl_open_t, pal, window, cx)),
            )
            .when_some(onboarding_overlay, |el, ob| el.child(ob))
            .when_some(
                (toast_t > 0.02)
                    .then(|| self.status_hint.clone())
                    .flatten(),
                |el, msg| {
                    let reduce = cx.reduce_motion();
                    let t_vis = if reduce {
                        if self.status_hint_active { 1.0 } else { 0.0 }
                    } else {
                        toast_t.clamp(0.0, 1.0)
                    };
                    let base_bottom = if self.nl_mode == NlMode::Picking {
                        66.0
                    } else {
                        18.0
                    };
                    let slide_up = if reduce { 0.0 } else { (1.0 - t_vis) * 10.0 };
                    el.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(base_bottom - slide_up))
                            .flex()
                            .justify_center()
                            .opacity(smoothstep(0.0, 0.85, t_vis))
                            .child(
                                div()
                                    .max_w(px(360.0))
                                    .py_1p5()
                                    .px_3p5()
                                    .rounded(px(999.0))
                                    .bg(pal.text_primary)
                                    .text_color(pal.bg_window)
                                    .text_xs()
                                    .font_medium()
                                    .shadow_md()
                                    .truncate()
                                    .child(msg),
                            ),
                    )
                },
            )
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
