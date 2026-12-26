use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use day0_core::backup::{
    BackupConfig, RestoreMode, SnapshotSlot, build_backup_envelope_with_screen_time,
    compute_data_fingerprint, parse_and_verify_backup, select_gfs_prune_ids,
    serialize_backup_envelope,
};
use day0_core::google_cal::{
    GoogleCalendarConfig, export_events_to_ics, is_ics_complete, parse_ics_events_with_source,
};
use day0_core::history::{HistoryStack, UndoAction};
use day0_core::layout::{
    AdaptiveGridBlock, AllDaySpan, MonthWeekLayout, YearCalendarIndex, build_year_index,
    events_for_day_sorted, layout_all_day, layout_days_timed_adaptive_batch,
    layout_month_week_with_sort, month_grid_dates,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{
    AppLang, AppPrefs, CalendarColor, CalendarEvent, MAX_DAY_END_HOUR, MAX_DAY_END_MINS,
    MAX_PREP_MINS, MonthSortOrder, PrepKind, Recurrence, RecurrenceRule, TodoItem,
};
use day0_core::nlp::{
    NlTargetKind, ParsedSchedule, SlotCandidate, parse_nl_schedule_at, solve_candidates,
};
use day0_core::recurrence::{RecurringMutationOp, RecurringScope, plan_recurring_mutation};
use day0_core::screen_time_sync::{
    StDaySummaryView, StDayView, StoredScreenTimeDay, StoredScreenTimeMeta,
    localize_category_name, merge_screen_time_snapshots, reconstruct_day_view,
    reconstruct_summary_view,
};
use day0_core::storage::Day0Store;
use day0_core::sync_diff::{
    GlobalResolutionOverride, ResolutionRequest, SyncBaseSnapshot, SyncDiffReport,
    apply_sync_resolution, compute_sync_diff,
};
use day0_core::updater::{
    ReleaseInfo, ReleaseNoteBlock, ReleasePlatform, bundled_release_notes, is_newer_version,
    is_trusted_download_url, parse_github_release_json_for, parse_release_notes,
};
use day0_core::weather::{
    DailyWeather, WeatherCity, parse_xiaomi_city_search, parse_xiaomi_forecast,
};

const MAX_ST_DAY_CACHE: usize = 36;

struct FfiEngine {
    store: Day0Store,
    events: Vec<CalendarEvent>,
    todos: Vec<TodoItem>,
    prefs: AppPrefs,
    /// Preserves unknown/future JSON keys stored in kv["prefs"] across save_prefs merges.
    raw_prefs_extra: serde_json::Map<String, serde_json::Value>,
    mobile_ui_state: serde_json::Value,
    events_rev: u64,
    todos_rev: u64,
    screen_time_rev: u64,
    /// Cached year index keyed by (year, focus_mask, hidden_color_bits, events_rev).
    year_cache: Option<(i32, bool, u16, u64, YearCalendarIndex)>,
    /// Lazy Screen Time metadata cache keyed by screen_time_rev.
    st_meta_cache: Option<(u64, Option<StoredScreenTimeMeta>)>,
    /// Bounded lazy per-day Screen Time cache (max 36 entries, oldest evicted; None caches empty days).
    st_day_cache: Vec<(NaiveDate, Option<StoredScreenTimeDay>)>,
    history: HistoryStack,
}

impl FfiEngine {
    fn bump_events_rev(&mut self) {
        self.events_rev = self.events_rev.wrapping_add(1);
        self.year_cache = None;
    }

    fn bump_todos_rev(&mut self) {
        self.todos_rev = self.todos_rev.wrapping_add(1);
    }

    fn bump_screen_time_rev(&mut self) {
        self.screen_time_rev = self.screen_time_rev.wrapping_add(1);
        self.st_meta_cache = None;
        self.st_day_cache.clear();
    }

    fn ensure_st_meta_cache(&mut self) {
        let hit = self
            .st_meta_cache
            .as_ref()
            .is_some_and(|(rev, _)| *rev == self.screen_time_rev);
        if !hit {
            let meta = self.store.load_screen_time_meta();
            self.st_meta_cache = Some((self.screen_time_rev, meta));
        }
    }

    fn upsert_event_in_mem(&mut self, ev: CalendarEvent) {
        if let Some(slot) = self.events.iter_mut().find(|e| e.id == ev.id) {
            *slot = ev;
        } else {
            self.events.push(ev);
        }
    }

    fn upsert_todo_in_mem(&mut self, todo: TodoItem, insert_front: bool) {
        if let Some(slot) = self.todos.iter_mut().find(|t| t.id == todo.id) {
            *slot = todo;
        } else if insert_front {
            self.todos.insert(0, todo);
        } else {
            self.todos.push(todo);
        }
    }
}

static ENGINE: Mutex<Option<FfiEngine>> = Mutex::new(None);

fn to_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":"invalid utf8"}"#).unwrap())
        .into_raw()
}

/// 统一 C-ABI 调度入口（Android `.so` / iOS 静态库 / Windows `.dll` 通用）。
/// 调用方必须通过 `day0_free_string` 释放返回的指针。
#[unsafe(no_mangle)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn day0_call(method: *const c_char, payload: *const c_char) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if method.is_null() {
            return Err("null method pointer".to_string());
        }
        let m = unsafe { CStr::from_ptr(method) }
            .to_str()
            .map_err(|_| "invalid method utf8".to_string())?;
        let p = if payload.is_null() {
            "{}"
        } else {
            unsafe { CStr::from_ptr(payload) }
                .to_str()
                .map_err(|_| "invalid payload utf8".to_string())?
        };
        dispatch(m, p)
    });

    match result {
        Ok(Ok(json)) => to_c_string(json),
        Ok(Err(err)) => {
            to_c_string(serde_json::json!({ "ok": false, "error": err }).to_string())
        }
        Err(_) => to_c_string(r#"{"ok":false,"error":"rust panic"}"#.to_string()),
    }
}

/// 释放由 `day0_call` 分配的 C 字符串。
#[unsafe(no_mangle)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn day0_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

fn with_engine<T>(f: impl FnOnce(&mut FfiEngine) -> Result<T, String>) -> Result<T, String> {
    let mut guard = ENGINE
        .lock()
        .map_err(|_| "engine lock poisoned".to_string())?;
    let engine = guard
        .as_mut()
        .ok_or_else(|| "database not initialized; call init_db first".to_string())?;
    f(engine)
}

fn default_true() -> bool {
    true
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

fn parse_optional_req<T: serde::de::DeserializeOwned + Default>(
    payload: &str,
) -> Result<T, String> {
    if payload.trim().is_empty() {
        Ok(T::default())
    } else {
        serde_json::from_str(payload).map_err(|e| format!("bad request payload: {e}"))
    }
}

fn load_prefs_and_extra(
    store: &Day0Store,
) -> (AppPrefs, serde_json::Map<String, serde_json::Value>) {
    let default_obj = match serde_json::to_value(AppPrefs::default()) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let Some(raw) = store.load_kv_raw("prefs") else {
        return (AppPrefs::default(), serde_json::Map::new());
    };
    let Ok(serde_json::Value::Object(raw_map)) = serde_json::from_str::<serde_json::Value>(&raw)
    else {
        return (AppPrefs::default(), serde_json::Map::new());
    };

    let mut known_map = default_obj;
    let mut extra = serde_json::Map::new();
    for (k, v) in raw_map {
        if known_map.contains_key(&k) {
            known_map.insert(k, v);
        } else {
            extra.insert(k, v);
        }
    }
    let prefs = serde_json::from_value::<AppPrefs>(serde_json::Value::Object(known_map))
        .unwrap_or_else(|_| store.load_prefs());
    (prefs, extra)
}

fn prefs_to_merged_value(
    prefs: &AppPrefs,
    raw_extra: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut map = match serde_json::to_value(prefs)
        .map_err(|e| format!("failed to serialize prefs: {e}"))?
    {
        serde_json::Value::Object(m) => m,
        _ => return Err("prefs did not serialize to a JSON object".to_string()),
    };
    for (k, v) in raw_extra {
        if !map.contains_key(k) {
            map.insert(k.clone(), v.clone());
        }
    }
    Ok(serde_json::Value::Object(map))
}

fn persist_prefs(engine: &FfiEngine) -> Result<(), String> {
    let merged = prefs_to_merged_value(&engine.prefs, &engine.raw_prefs_extra)?;
    let json =
        serde_json::to_string(&merged).map_err(|e| format!("failed to encode prefs: {e}"))?;
    engine.store.save_kv_raw("prefs", json);
    Ok(())
}

fn write_pre_restore_safety_snapshot(
    engine: &FfiEngine,
    dir: &str,
    device_name: Option<&str>,
) -> Result<String, String> {
    let safety_env = build_backup_envelope_with_screen_time(
        &engine.events,
        &engine.todos,
        &engine.prefs,
        device_name.unwrap_or(""),
        None,
    )?;
    let safety_json = serialize_backup_envelope(&safety_env)?;
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("create safety backup dir failed: {e}"))?;
    let ts = Local::now().format("%Y%m%d-%H%M%S-%3f");
    let path = PathBuf::from(dir).join(format!("day0-pre-restore-{ts}.day0backup"));
    std::fs::write(&path, safety_json.as_bytes())
        .map_err(|e| format!("write safety backup failed: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

fn hidden_color_bits(hidden: &[CalendarColor]) -> u16 {
    let mut bits = 0u16;
    for c in hidden {
        if let Some(idx) = CalendarColor::ALL.iter().position(|x| x == c) {
            bits |= 1u16 << idx;
        }
    }
    bits
}

fn filter_visible_events<'a>(
    events: &'a [CalendarEvent],
    hidden: &[CalendarColor],
) -> Cow<'a, [CalendarEvent]> {
    if hidden.is_empty() {
        Cow::Borrowed(events)
    } else {
        let set: HashSet<CalendarColor> = hidden.iter().copied().collect();
        Cow::Owned(
            events
                .iter()
                .filter(|e| !set.contains(&e.color))
                .cloned()
                .collect(),
        )
    }
}

fn canonical_event_action_label(label: Option<&str>, is_new: bool) -> &'static str {
    match label.map(str::trim) {
        Some("移动日程") | Some("move") => "移动日程",
        Some("调整开始时间") | Some("resize_top") => "调整开始时间",
        Some("调整结束时间") | Some("resize_bottom") => "调整结束时间",
        Some("调整准备时间") | Some("prep") => "调整准备时间",
        Some("调整时长") | Some("resize") => "调整时长",
        Some("切换卡片样式") | Some("toggle_style") => "切换卡片样式",
        Some("保存日程") | Some("save") => "保存日程",
        Some("更新日程") | Some("update") => "更新日程",
        Some("新建日程") | Some("create") => "新建日程",
        Some("拖拽新建") | Some("drag_create") => "拖拽新建",
        Some("改期全天日程") | Some("移动全天日程") => "改期全天日程",
        Some("调整跨天日程") => "调整跨天日程",
        Some("重排待办") => "重排待办",
        _ => {
            if is_new {
                "新建日程"
            } else {
                "更新日程"
            }
        }
    }
}

fn localize_action_label(lang: AppLang, label: &str) -> &str {
    if lang == AppLang::Zh {
        return label;
    }
    match label {
        "移动日程" => "予定を移動",
        "调整开始时间" => "開始時刻を調整",
        "调整结束时间" => "終了時刻を調整",
        "调整准备时间" => "移動・準備を調整",
        "调整时长" => "長さを調整",
        "切换卡片样式" => "カード表示を切替",
        "保存日程" | "更新日程" => "予定を保存",
        "新建日程" | "拖拽新建" => "予定を作成",
        "删除日程" => "予定を削除",
        "更新此日程" => "この予定を保存",
        "更新后续日程" => "今後の予定を保存",
        "更新重复日程" | "更新全部日程" => "繰り返し予定を保存",
        "删除此日程" => "この予定を削除",
        "删除后续日程" => "今後の予定を削除",
        "删除重复日程" | "删除全部日程" => "繰り返し予定を削除",
        "还原单次例外" => "例外を元に戻す",
        "改期全天日程" | "移动全天日程" => "終日予定を移動",
        "调整跨天日程" => "終日予定の日数を調整",
        "重排待办" => "タスクを再配置",
        "排入日程" => "タスクを予定に配置",
        "退回待办" => "タスクに戻す",
        "转为待办" => "タスクに変換",
        "复制为待办" => "タスクに複製",
        "删除待办" => "タスクを削除",
        "新建待办" => "タスクを作成",
        "自然语言新建待办" => "自然言語でタスク作成",
        "自然语言创建并排期待办" => "自然言語でタスク予定化",
        "自然语言新建" | "自然语言安排日程" => "自然言語で予定作成",
        other => other,
    }
}

fn default_scope_this() -> RecurringScope {
    RecurringScope::This
}

fn default_recurring_action_label(op: &str, scope: RecurringScope) -> &'static str {
    match (op, scope) {
        ("update", RecurringScope::This) => "更新此日程",
        ("update", RecurringScope::Following) => "更新后续日程",
        ("update", RecurringScope::All) => "更新重复日程",
        ("delete", RecurringScope::This) => "删除此日程",
        ("delete", RecurringScope::Following) => "删除后续日程",
        ("delete", RecurringScope::All) => "删除重复日程",
        ("reset_exception", _) => "还原单次例外",
        _ => "更新重复日程",
    }
}

// ───────────────────────── Request / Response DTOs ─────────────────────────

#[derive(Deserialize)]
struct InitDbReq {
    path: String,
}

#[derive(Serialize)]
struct InitDbResp {
    ok: bool,
    events_rev: u64,
    todos_rev: u64,
    screen_time_rev: u64,
}

#[derive(Serialize)]
struct SnapshotResp<'a> {
    ok: bool,
    events: &'a [CalendarEvent],
    todos: &'a [TodoItem],
    prefs: serde_json::Value,
    mobile_ui_state: &'a serde_json::Value,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
    screen_time_rev: u64,
}

#[derive(Deserialize)]
struct SaveMobileUiStateReq {
    state: serde_json::Value,
}

#[derive(Deserialize)]
struct SavePrefsReq {
    prefs: serde_json::Value,
}

#[derive(Serialize)]
struct SavePrefsResp {
    ok: bool,
    prefs: serde_json::Value,
}

#[derive(Deserialize)]
struct UpsertEventReq {
    event: CalendarEvent,
    #[serde(default = "default_true")]
    record_undo: bool,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Serialize)]
struct UpsertEventResp {
    ok: bool,
    synced_todo: Option<TodoItem>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct DeleteEventReq {
    id: String,
    #[serde(default = "default_true")]
    record_undo: bool,
}

#[derive(Serialize)]
struct DeleteEventResp {
    ok: bool,
    unlinked_todo: Option<TodoItem>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct ApplyEventBatchReq {
    #[serde(default)]
    upserts: Vec<CalendarEvent>,
    #[serde(default)]
    delete_ids: Vec<String>,
}

#[derive(Serialize)]
struct ApplyEventBatchResp {
    ok: bool,
    events_rev: u64,
}

#[derive(Deserialize)]
struct MutateRecurringEventReq {
    master_id: String,
    occurrence_date: NaiveDate,
    #[serde(default = "default_scope_this")]
    scope: RecurringScope,
    op: String,
    #[serde(default)]
    event: Option<CalendarEvent>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default = "default_true")]
    record_undo: bool,
}

#[derive(Serialize)]
struct MutateRecurringEventResp<'a> {
    ok: bool,
    events: &'a [CalendarEvent],
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    primary_event_id: Option<String>,
}

#[derive(Deserialize)]
struct UpsertTodoReq {
    todo: TodoItem,
    #[serde(default = "default_true")]
    record_undo: bool,
}

#[derive(Serialize)]
struct UpsertTodoResp {
    ok: bool,
    synced_event: Option<CalendarEvent>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct DeleteTodoReq {
    id: String,
    #[serde(default = "default_true")]
    delete_linked_event: bool,
    #[serde(default = "default_true")]
    record_undo: bool,
}

#[derive(Serialize)]
struct DeleteTodoResp {
    ok: bool,
    deleted_event_id: Option<String>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct ScheduleTodoReq {
    todo_id: String,
    date: NaiveDate,
    start_min: u16,
    end_min: u16,
    #[serde(default)]
    all_day: bool,
}

#[derive(Serialize)]
struct ScheduleTodoResp {
    ok: bool,
    todo: TodoItem,
    event: CalendarEvent,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct UnscheduleTodoReq {
    todo_id: String,
}

#[derive(Serialize)]
struct UnscheduleTodoResp {
    ok: bool,
    todo: TodoItem,
    removed_event_id: Option<String>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct ConvertEventToTodoReq {
    event_id: String,
    #[serde(default = "default_true")]
    remove_event: bool,
}

#[derive(Serialize)]
struct ConvertEventToTodoResp {
    ok: bool,
    todo: TodoItem,
    removed_event_id: Option<String>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize, Default)]
struct HistoryReq {
    #[serde(default)]
    lang: Option<AppLang>,
}

#[derive(Serialize)]
struct HistoryResp<'a> {
    ok: bool,
    applied: bool,
    label: String,
    events: &'a [CalendarEvent],
    todos: &'a [TodoItem],
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Deserialize)]
struct LayoutAdaptiveReq {
    days: Vec<NaiveDate>,
    hour_height: f32,
    col_width: f32,
    #[serde(default)]
    focus_mask: bool,
    #[serde(default)]
    hidden_colors: Vec<CalendarColor>,
    #[serde(default)]
    day_end_hour: Option<u8>,
}

#[derive(Serialize)]
struct LayoutAdaptiveResp {
    ok: bool,
    all_day: Vec<AllDaySpan>,
    all_day_lanes: usize,
    columns: Vec<Vec<AdaptiveGridBlock>>,
}

#[derive(Deserialize)]
struct LayoutMonthReq {
    year: i32,
    month: u32,
    #[serde(default)]
    focus_mask: bool,
    #[serde(default)]
    sort_order: MonthSortOrder,
    #[serde(default)]
    hidden_colors: Vec<CalendarColor>,
}

#[derive(Serialize)]
struct LayoutMonthResp {
    ok: bool,
    weeks: Vec<MonthWeekLayout>,
}

#[derive(Deserialize)]
struct YearIndexReq {
    year: i32,
    #[serde(default)]
    focus_mask: bool,
    #[serde(default)]
    hidden_colors: Vec<CalendarColor>,
}

#[derive(Serialize)]
struct YearIndexResp<'a> {
    ok: bool,
    index: &'a YearCalendarIndex,
}

#[derive(Deserialize)]
struct EventsForDayReq {
    day: NaiveDate,
    #[serde(default)]
    sort_order: MonthSortOrder,
    #[serde(default)]
    hidden_colors: Vec<CalendarColor>,
}

#[derive(Serialize)]
struct EventsForDayResp {
    ok: bool,
    events: Vec<CalendarEvent>,
}

#[derive(Deserialize)]
struct LunarLabelsReq {
    days: Vec<NaiveDate>,
    #[serde(default)]
    lang: AppLang,
}

#[derive(Serialize)]
struct LunarLabelsResp {
    ok: bool,
    labels: Vec<String>,
}

#[derive(Deserialize)]
struct ParseSolveNlReq {
    input: String,
    visible_days: Vec<NaiveDate>,
    today: NaiveDate,
    now_mins: u16,
    #[serde(default)]
    lang: AppLang,
    day_soft: Option<bool>,
    time_soft: Option<bool>,
    duration_mins: Option<u16>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    prep_mins: Option<Option<u16>>,
    prep_kind: Option<PrepKind>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    followup_mins: Option<Option<u16>>,
    color: Option<CalendarColor>,
    target: Option<NlTargetKind>,
    all_day: Option<bool>,
    #[serde(default)]
    recurrence: Option<Recurrence>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    recurrence_rule: Option<Option<RecurrenceRule>>,
    #[serde(default)]
    hidden_colors: Vec<CalendarColor>,
}

#[derive(Serialize)]
struct ParseSolveNlResp {
    ok: bool,
    spec: ParsedSchedule,
    candidates: Vec<SlotCandidate>,
}

#[derive(Deserialize)]
struct CommitNlReq {
    spec: ParsedSchedule,
    #[serde(default)]
    candidate: Option<SlotCandidate>,
    #[serde(default)]
    lang: AppLang,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    solid_accent: bool,
    #[serde(default)]
    striped: bool,
    #[serde(default)]
    secondary: bool,
}

#[derive(Serialize)]
struct CommitNlResp {
    ok: bool,
    created: Vec<CalendarEvent>,
    created_events: Vec<CalendarEvent>,
    created_todo: Option<TodoItem>,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
}

#[derive(Serialize)]
struct LoadBackupConfigResp {
    ok: bool,
    config: BackupConfig,
}

#[derive(Deserialize)]
struct SaveBackupConfigReq {
    config: BackupConfig,
}

#[derive(Serialize)]
struct BackupFingerprintResp {
    ok: bool,
    fingerprint: String,
}

#[derive(Deserialize)]
struct BackupExportReq {
    #[serde(default)]
    device_name: Option<String>,
    #[serde(default = "default_true")]
    include_screen_time: bool,
}

impl Default for BackupExportReq {
    fn default() -> Self {
        Self {
            device_name: None,
            include_screen_time: true,
        }
    }
}

#[derive(Serialize)]
struct BackupExportResp {
    ok: bool,
    json: String,
    checksum: String,
    events_count: usize,
    todos_count: usize,
    exported_at: String,
    has_screen_time: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen_time_checksum: Option<String>,
}

#[derive(Deserialize)]
struct BackupInspectReq {
    raw: String,
}

#[derive(Serialize)]
struct BackupInspectResp {
    ok: bool,
    schema_version: u32,
    exported_at: String,
    device_name: String,
    checksum: String,
    events_count: usize,
    todos_count: usize,
    has_screen_time: bool,
    screen_time_days: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen_time_checksum: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RestoreModeReq {
    Merge,
    Replace,
}

#[derive(Deserialize)]
struct BackupRestoreReq {
    raw: String,
    mode: RestoreModeReq,
    #[serde(default)]
    safety_backup_dir: Option<String>,
    #[serde(default)]
    device_name: Option<String>,
}

#[derive(Serialize)]
struct BackupRestoreResp<'a> {
    ok: bool,
    restored_events: usize,
    restored_todos: usize,
    safety_path: Option<String>,
    events: &'a [CalendarEvent],
    todos: &'a [TodoItem],
    prefs: serde_json::Value,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
    screen_time_rev: u64,
    has_screen_time: bool,
}

#[derive(Deserialize)]
struct SnapshotSlotReq {
    id: String,
    created_at_utc: DateTime<Utc>,
    #[serde(default)]
    is_safety: bool,
}

#[derive(Deserialize)]
struct BackupGfsPruneReq {
    slots: Vec<SnapshotSlotReq>,
    #[serde(default)]
    now_utc: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct BackupGfsPruneResp {
    ok: bool,
    pruned_ids: Vec<String>,
}

#[derive(Deserialize)]
struct BackupSaveSyncBaseReq {
    rev: u64,
    #[serde(default)]
    raw: Option<String>,
}

#[derive(Serialize)]
struct BackupSaveSyncBaseData {
    saved_rev: u64,
}

#[derive(Serialize)]
struct BackupSaveSyncBaseResp {
    ok: bool,
    data: BackupSaveSyncBaseData,
}

#[derive(Deserialize)]
struct BackupDiffReq {
    remote_raw: String,
    remote_rev: u64,
    #[serde(default)]
    last_remote_rev: Option<u64>,
    #[serde(default)]
    local_edit_ts: Option<i64>,
}

#[derive(Serialize)]
struct BackupDiffResp {
    ok: bool,
    data: SyncDiffReport,
}

#[derive(Deserialize)]
struct BackupResolveConflictReq {
    remote_raw: String,
    remote_rev: u64,
    #[serde(default)]
    last_remote_rev: Option<u64>,
    #[serde(default)]
    local_edit_ts: Option<i64>,
    #[serde(default)]
    resolution: ResolutionRequest,
    #[serde(default)]
    safety_backup_dir: Option<String>,
    #[serde(default)]
    device_name: Option<String>,
}

#[derive(Serialize)]
struct BackupResolveConflictData<'a> {
    restored_events: usize,
    restored_todos: usize,
    safety_path: Option<String>,
    events: &'a [CalendarEvent],
    todos: &'a [TodoItem],
    prefs: serde_json::Value,
    can_undo: bool,
    can_redo: bool,
    events_rev: u64,
    todos_rev: u64,
    screen_time_rev: u64,
    has_screen_time: bool,
    fingerprint: String,
    remote_fingerprint: String,
    export_json: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen_time_checksum: Option<String>,
}

#[derive(Serialize)]
struct BackupResolveConflictResp<'a> {
    ok: bool,
    data: BackupResolveConflictData<'a>,
}

#[derive(Deserialize)]
struct WeatherParseCitiesReq {
    raw: String,
}

#[derive(Serialize)]
struct WeatherParseCitiesResp {
    ok: bool,
    cities: Vec<WeatherCity>,
}

#[derive(Deserialize)]
struct WeatherParseForecastReq {
    raw: String,
    today: NaiveDate,
}

#[derive(Serialize)]
struct WeatherParseForecastResp {
    ok: bool,
    days: Vec<DailyWeather>,
}

#[derive(Deserialize)]
struct UpdaterParseReleaseReq {
    raw: String,
    current_version: String,
    #[serde(default)]
    platform: Option<String>,
}

#[derive(Serialize)]
struct UpdaterParseReleaseResp {
    ok: bool,
    has_update: bool,
    is_trusted_url: bool,
    release: ReleaseInfo,
    note_blocks: Vec<ReleaseNoteBlock>,
}

#[derive(Deserialize, Default)]
struct UpdaterBundledNotesReq {
    #[serde(default)]
    lang: AppLang,
}

#[derive(Serialize)]
struct UpdaterBundledNotesResp {
    ok: bool,
    title: &'static str,
    blocks: Vec<ReleaseNoteBlock>,
}

#[derive(Deserialize)]
struct IcsParseAndApplyReq {
    raw: String,
    feed_id: String,
    color: CalendarColor,
}

#[derive(Serialize)]
struct IcsParseAndApplyResp {
    ok: bool,
    upserted: usize,
    deleted: usize,
    events_rev: u64,
}

#[derive(Serialize)]
struct IcsExportResp {
    ok: bool,
    ics: String,
}

#[derive(Serialize)]
struct LoadGoogleConfigResp {
    ok: bool,
    config: GoogleCalendarConfig,
}

#[derive(Deserialize)]
struct SaveGoogleConfigReq {
    config: GoogleCalendarConfig,
}

#[derive(Deserialize, Default)]
struct EmptyReq {}

#[derive(Deserialize, Default)]
struct StMetaReq {
    #[serde(default)]
    lang: Option<AppLang>,
}

#[derive(Serialize)]
struct StMetaCategoryResp {
    id: String,
    name: String,
    color_hex: u32,
}

#[derive(Serialize)]
struct StMetaResp {
    ok: bool,
    has_data: bool,
    exported_at: Option<String>,
    source_device: Option<String>,
    checksum: Option<String>,
    total_days: usize,
    detail_days: usize,
    earliest_date: Option<NaiveDate>,
    latest_date: Option<NaiveDate>,
    latest_detail_date: Option<NaiveDate>,
    categories: Vec<StMetaCategoryResp>,
    screen_time_rev: u64,
}

#[derive(Deserialize)]
struct StRangeDaysReq {
    start_date: NaiveDate,
    end_date: NaiveDate,
    #[serde(default)]
    bucket_mins: Option<u16>,
    #[serde(default)]
    merge_gap_mins: Option<u16>,
    #[serde(default)]
    max_lanes: Option<u8>,
    #[serde(default)]
    lang: Option<AppLang>,
}

#[derive(Serialize)]
struct StRangeDaysResp {
    ok: bool,
    screen_time_rev: u64,
    days: Vec<StDayView>,
}

#[derive(Deserialize)]
struct StSummariesReq {
    start_date: NaiveDate,
    end_date: NaiveDate,
    #[serde(default)]
    lang: Option<AppLang>,
}

#[derive(Serialize)]
struct StSummariesResp {
    ok: bool,
    screen_time_rev: u64,
    days: Vec<StDaySummaryView>,
}

#[derive(Serialize)]
struct StClearResp {
    ok: bool,
    screen_time_rev: u64,
}

// ───────────────────────── Engine Dispatch ─────────────────────────

fn dispatch(method: &str, payload: &str) -> Result<String, String> {
    match method {
        // ── Lifecycle ──
        "init_db" => {
            let req: InitDbReq =
                serde_json::from_str(payload).map_err(|e| format!("bad init_db req: {e}"))?;
            let mut guard = ENGINE
                .lock()
                .map_err(|_| "engine lock poisoned".to_string())?;
            let should_drop_prev = if let Some(prev) = guard.as_ref() {
                prev.store.flush();
                prev.store.db_path() == Path::new(&req.path)
            } else {
                false
            };
            if should_drop_prev {
                *guard = None;
            }
            let store = Day0Store::open_at(req.path)?;
            let events = store.load_events();
            let todos = store.load_todos();
            let (prefs, raw_prefs_extra) = load_prefs_and_extra(&store);
            let mobile_ui_state = store
                .load_kv_raw("mobile_ui_state")
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .unwrap_or_else(|| serde_json::json!({}));

            let engine = FfiEngine {
                store,
                events,
                todos,
                prefs,
                raw_prefs_extra,
                mobile_ui_state,
                events_rev: 1,
                todos_rev: 1,
                screen_time_rev: 1,
                year_cache: None,
                st_meta_cache: None,
                st_day_cache: Vec::new(),
                history: HistoryStack::new(),
            };
            let resp = InitDbResp {
                ok: true,
                events_rev: engine.events_rev,
                todos_rev: engine.todos_rev,
                screen_time_rev: engine.screen_time_rev,
            };
            *guard = Some(engine);
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "snapshot" => with_engine(|engine| {
            let prefs = prefs_to_merged_value(&engine.prefs, &engine.raw_prefs_extra)?;
            let resp = SnapshotResp {
                ok: true,
                events: &engine.events,
                todos: &engine.todos,
                prefs,
                mobile_ui_state: &engine.mobile_ui_state,
                can_undo: engine.history.can_undo(),
                can_redo: engine.history.can_redo(),
                events_rev: engine.events_rev,
                todos_rev: engine.todos_rev,
                screen_time_rev: engine.screen_time_rev,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }),
        "flush" => with_engine(|engine| {
            engine.store.flush();
            Ok(r#"{"ok":true}"#.to_string())
        }),
        "shrink_memory" => with_engine(|engine| {
            engine.store.shrink_memory();
            engine.year_cache = None;
            engine.st_meta_cache = None;
            engine.st_day_cache.clear();
            engine.st_day_cache.shrink_to_fit();
            Ok(r#"{"ok":true}"#.to_string())
        }),
        "save_mobile_ui_state" => {
            let req: SaveMobileUiStateReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad save_mobile_ui_state: {e}"))?;
            let encoded =
                serde_json::to_string(&req.state).map_err(|e| format!("encode state: {e}"))?;
            with_engine(|engine| {
                engine.mobile_ui_state = req.state;
                engine.store.save_kv_raw("mobile_ui_state", encoded);
                Ok(r#"{"ok":true}"#.to_string())
            })
        }
        "save_prefs" => {
            let req: SavePrefsReq =
                serde_json::from_str(payload).map_err(|e| format!("bad save_prefs: {e}"))?;
            let serde_json::Value::Object(patch) = req.prefs else {
                return Err("bad save_prefs: prefs must be a JSON object".to_string());
            };
            with_engine(|engine| {
                let mut known_map = match serde_json::to_value(&engine.prefs)
                    .map_err(|e| format!("serialize prefs: {e}"))?
                {
                    serde_json::Value::Object(m) => m,
                    _ => return Err("prefs did not serialize to a JSON object".to_string()),
                };
                let mut next_extra = engine.raw_prefs_extra.clone();
                for (k, v) in patch {
                    if known_map.contains_key(&k) {
                        known_map.insert(k, v);
                    } else {
                        next_extra.insert(k, v);
                    }
                }
                let next_prefs: AppPrefs =
                    serde_json::from_value(serde_json::Value::Object(known_map))
                        .map_err(|e| format!("invalid prefs patch: {e}"))?;
                engine.prefs = next_prefs;
                engine.raw_prefs_extra = next_extra;
                persist_prefs(engine)?;
                let merged = prefs_to_merged_value(&engine.prefs, &engine.raw_prefs_extra)?;
                let resp = SavePrefsResp {
                    ok: true,
                    prefs: merged,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }

        // ── Events & Todos ──
        "upsert_event" => {
            let req: UpsertEventReq =
                serde_json::from_str(payload).map_err(|e| format!("bad upsert_event: {e}"))?;
            with_engine(|engine| {
                let before = engine
                    .events
                    .iter()
                    .find(|e| e.id == req.event.id)
                    .cloned();
                engine.store.upsert_event(&req.event)?;
                engine.upsert_event_in_mem(req.event.clone());
                engine.bump_events_rev();

                let mut synced_todo: Option<TodoItem> = None;
                if let Some(tid) = req.event.todo_id.as_deref()
                    && let Some(todo) = engine.todos.iter_mut().find(|t| t.id == tid)
                        && todo.completed != req.event.completed {
                            todo.completed = req.event.completed;
                            engine.store.upsert_todo(todo)?;
                            synced_todo = Some(todo.clone());
                        }
                if synced_todo.is_some() {
                    engine.bump_todos_rev();
                }

                if req.record_undo {
                    let lbl =
                        canonical_event_action_label(req.label.as_deref(), before.is_none());
                    engine.history.push(UndoAction::UpsertEvent {
                        label: lbl,
                        before,
                        after: req.event,
                    });
                }

                let resp = UpsertEventResp {
                    ok: true,
                    synced_todo,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "delete_event" => {
            let req: DeleteEventReq =
                serde_json::from_str(payload).map_err(|e| format!("bad delete_event: {e}"))?;
            with_engine(|engine| {
                let removed = engine.events.iter().find(|e| e.id == req.id).cloned();
                engine.store.delete_event(&req.id)?;
                if removed.is_some() {
                    engine.events.retain(|e| e.id != req.id);
                    engine.bump_events_rev();
                }

                let mut unlinked_todo: Option<TodoItem> = None;
                let mut todos_touched = false;
                for todo in &mut engine.todos {
                    if todo.scheduled_event_id.as_deref() == Some(req.id.as_str()) {
                        todo.scheduled_event_id = None;
                        engine.store.upsert_todo(todo)?;
                        if unlinked_todo.is_none() {
                            unlinked_todo = Some(todo.clone());
                        }
                        todos_touched = true;
                    }
                }
                if todos_touched {
                    engine.bump_todos_rev();
                }

                if req.record_undo
                    && let Some(removed_ev) = removed {
                        engine.history.push(UndoAction::DeleteEvent {
                            label: "删除日程",
                            removed: removed_ev,
                        });
                    }

                let resp = DeleteEventResp {
                    ok: true,
                    unlinked_todo,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "apply_event_batch" => {
            let req: ApplyEventBatchReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad apply_event_batch: {e}"))?;
            with_engine(|engine| {
                engine
                    .store
                    .apply_event_batch(&req.upserts, &req.delete_ids)?;
                if !req.delete_ids.is_empty() {
                    let del_set: HashSet<&str> =
                        req.delete_ids.iter().map(String::as_str).collect();
                    engine.events.retain(|e| !del_set.contains(e.id.as_str()));
                }
                for ev in req.upserts {
                    engine.upsert_event_in_mem(ev);
                }
                engine.bump_events_rev();
                let resp = ApplyEventBatchResp {
                    ok: true,
                    events_rev: engine.events_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "mutate_recurring_event" => {
            let req: MutateRecurringEventReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad mutate_recurring_event: {e}"))?;
            let op_norm = req.op.trim().to_ascii_lowercase();
            let mutation_op = match op_norm.as_str() {
                "update" => {
                    let ev = req.event.ok_or_else(|| {
                        "mutate_recurring_event op='update' requires event payload".to_string()
                    })?;
                    RecurringMutationOp::Update { event: ev }
                }
                "delete" => RecurringMutationOp::Delete,
                "reset_exception" => RecurringMutationOp::ResetException,
                other => return Err(format!("unknown recurring op: {other}")),
            };
            let action_label = req
                .label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| default_recurring_action_label(&op_norm, req.scope).to_string());

            with_engine(|engine| {
                let plan = plan_recurring_mutation(
                    &engine.events,
                    &req.master_id,
                    req.occurrence_date,
                    req.scope,
                    mutation_op,
                )?;
                engine
                    .store
                    .apply_event_batch(&plan.upserts, &plan.delete_ids)?;
                if !plan.delete_ids.is_empty() {
                    let del_set: HashSet<&str> =
                        plan.delete_ids.iter().map(String::as_str).collect();
                    engine.events.retain(|e| !del_set.contains(e.id.as_str()));
                }
                for ev in plan.upserts {
                    engine.upsert_event_in_mem(ev);
                }
                engine.bump_events_rev();

                if req.record_undo
                    && (!plan.undo_before.is_empty() || !plan.undo_after.is_empty())
                {
                    engine.history.push(UndoAction::MutateEventSet {
                        label: action_label,
                        before: plan.undo_before,
                        after: plan.undo_after,
                    });
                }

                let resp = MutateRecurringEventResp {
                    ok: true,
                    events: &engine.events,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    primary_event_id: plan.primary_event_id,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "upsert_todo" => {
            let req: UpsertTodoReq =
                serde_json::from_str(payload).map_err(|e| format!("bad upsert_todo: {e}"))?;
            with_engine(|engine| {
                let is_new = !engine.todos.iter().any(|t| t.id == req.todo.id);
                engine.store.upsert_todo(&req.todo)?;
                engine.upsert_todo_in_mem(req.todo.clone(), true);
                engine.bump_todos_rev();

                let mut synced_event: Option<CalendarEvent> = None;
                if let Some(ev_id) = req.todo.scheduled_event_id.as_deref()
                    && let Some(ev) = engine.events.iter_mut().find(|e| e.id == ev_id)
                        && ev.completed != req.todo.completed {
                            ev.completed = req.todo.completed;
                            engine.store.upsert_event(ev)?;
                            synced_event = Some(ev.clone());
                        }
                if synced_event.is_some() {
                    engine.bump_events_rev();
                }

                if is_new && req.record_undo {
                    engine.history.push(UndoAction::CreateTodo {
                        label: "新建待办",
                        created_todo: req.todo,
                        linked_event: None,
                    });
                }

                let resp = UpsertTodoResp {
                    ok: true,
                    synced_event,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "delete_todo" => {
            let req: DeleteTodoReq =
                serde_json::from_str(payload).map_err(|e| format!("bad delete_todo: {e}"))?;
            with_engine(|engine| {
                let removed_todo = engine.todos.iter().find(|t| t.id == req.id).cloned();
                engine.store.delete_todo(&req.id)?;
                if removed_todo.is_some() {
                    engine.todos.retain(|t| t.id != req.id);
                    engine.bump_todos_rev();
                }

                let mut linked_event: Option<CalendarEvent> = None;
                let mut deleted_event_id: Option<String> = None;
                let mut events_touched = false;
                if let Some(ref rt) = removed_todo
                    && let Some(ev_id) = rt.scheduled_event_id.as_deref() {
                        if req.delete_linked_event {
                            if let Some(ev) =
                                engine.events.iter().find(|e| e.id == ev_id).cloned()
                            {
                                engine.store.delete_event(ev_id)?;
                                engine.events.retain(|e| e.id != ev_id);
                                events_touched = true;
                                deleted_event_id = Some(ev_id.to_string());
                                linked_event = Some(ev);
                            }
                        } else if let Some(ev) = engine.events.iter_mut().find(|e| e.id == ev_id)
                            && ev.todo_id.as_deref() == Some(rt.id.as_str()) {
                                ev.todo_id = None;
                                engine.store.upsert_event(ev)?;
                                events_touched = true;
                            }
                    }
                if events_touched {
                    engine.bump_events_rev();
                }

                if req.record_undo
                    && let Some(rt) = removed_todo {
                        engine.history.push(UndoAction::DeleteTodo {
                            label: "删除待办",
                            removed_todo: rt,
                            linked_event,
                        });
                    }

                let resp = DeleteTodoResp {
                    ok: true,
                    deleted_event_id,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "schedule_todo" => {
            let req: ScheduleTodoReq =
                serde_json::from_str(payload).map_err(|e| format!("bad schedule_todo: {e}"))?;
            with_engine(|engine| {
                let todo_before = engine
                    .todos
                    .iter()
                    .find(|t| t.id == req.todo_id)
                    .cloned()
                    .ok_or_else(|| format!("todo not found: {}", req.todo_id))?;

                let (start_min, end_min) = if req.all_day {
                    (0, 0)
                } else {
                    let s = req.start_min.min(23 * 60 + 45);
                    let e = req.end_min.max(s.saturating_add(15)).min(MAX_DAY_END_MINS);
                    (s, e)
                };

                // If the todo already points to a live event, reschedule that event cleanly.
                if let Some(existing_id) = todo_before.scheduled_event_id.as_deref()
                    && let Some(old_ev) =
                        engine.events.iter().find(|e| e.id == existing_id).cloned()
                    {
                        let mut updated_ev = old_ev.clone();
                        updated_ev.start_date = req.date;
                        updated_ev.end_date = req.date;
                        updated_ev.all_day = req.all_day;
                        updated_ev.start_min = start_min;
                        updated_ev.end_min = end_min;
                        engine.store.upsert_event(&updated_ev)?;
                        engine.upsert_event_in_mem(updated_ev.clone());
                        engine.bump_events_rev();

                        engine.history.push(UndoAction::UpsertEvent {
                            label: "重排待办",
                            before: Some(old_ev),
                            after: updated_ev.clone(),
                        });

                        let resp = ScheduleTodoResp {
                            ok: true,
                            todo: todo_before,
                            event: updated_ev,
                            can_undo: engine.history.can_undo(),
                            can_redo: engine.history.can_redo(),
                            events_rev: engine.events_rev,
                            todos_rev: engine.todos_rev,
                        };
                        return serde_json::to_string(&resp).map_err(|e| e.to_string());
                    }

                let ev = CalendarEvent {
                    id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                    title: todo_before.title.clone(),
                    notes: todo_before.notes.clone(),
                    start_date: req.date,
                    end_date: req.date,
                    all_day: req.all_day,
                    start_min,
                    end_min,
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
                engine.store.upsert_event(&ev)?;
                let mut todo_after = todo_before.clone();
                todo_after.scheduled_event_id = Some(ev.id.clone());
                todo_after.due_date = Some(req.date);
                engine.store.upsert_todo(&todo_after)?;

                engine.upsert_event_in_mem(ev.clone());
                engine.upsert_todo_in_mem(todo_after.clone(), false);
                engine.bump_events_rev();
                engine.bump_todos_rev();

                engine.history.push(UndoAction::ScheduleTodo {
                    label: "排入日程",
                    todo_before,
                    todo_after: todo_after.clone(),
                    event: ev.clone(),
                });

                let resp = ScheduleTodoResp {
                    ok: true,
                    todo: todo_after,
                    event: ev,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "unschedule_todo" => {
            let req: UnscheduleTodoReq =
                serde_json::from_str(payload).map_err(|e| format!("bad unschedule_todo: {e}"))?;
            with_engine(|engine| {
                let todo_before = engine
                    .todos
                    .iter()
                    .find(|t| t.id == req.todo_id)
                    .cloned()
                    .ok_or_else(|| format!("todo not found: {}", req.todo_id))?;

                let mut todo_after = todo_before.clone();
                let mut removed_event_id: Option<String> = None;

                if let Some(ev_id) = todo_before.scheduled_event_id.clone() {
                    todo_after.scheduled_event_id = None;
                    if let Some(removed_event) =
                        engine.events.iter().find(|e| e.id == ev_id).cloned()
                    {
                        engine.store.delete_event(&ev_id)?;
                        engine.events.retain(|e| e.id != ev_id);
                        engine.bump_events_rev();

                        engine.store.upsert_todo(&todo_after)?;
                        engine.upsert_todo_in_mem(todo_after.clone(), false);
                        engine.bump_todos_rev();

                        removed_event_id = Some(ev_id);
                        engine.history.push(UndoAction::UnscheduleTodo {
                            label: "退回待办",
                            todo_before,
                            todo_after: todo_after.clone(),
                            removed_event,
                        });
                    } else {
                        engine.store.upsert_todo(&todo_after)?;
                        engine.upsert_todo_in_mem(todo_after.clone(), false);
                        engine.bump_todos_rev();
                    }
                }

                let resp = UnscheduleTodoResp {
                    ok: true,
                    todo: todo_after,
                    removed_event_id,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "convert_event_to_todo" => {
            let req: ConvertEventToTodoReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad convert_event_to_todo: {e}"))?;
            with_engine(|engine| {
                let ev = engine
                    .events
                    .iter()
                    .find(|e| e.id == req.event_id)
                    .cloned()
                    .ok_or_else(|| format!("event not found: {}", req.event_id))?;

                let created_todo = TodoItem {
                    id: format!("todo-{}", uuid::Uuid::new_v4().simple()),
                    title: ev.title.clone(),
                    notes: ev.notes.clone(),
                    due_date: Some(ev.start_date),
                    priority: 1,
                    color: ev.color,
                    completed: ev.completed,
                    scheduled_event_id: None,
                    created_at_ms: Local::now().timestamp_millis(),
                };
                engine.store.upsert_todo(&created_todo)?;

                let mut removed_event: Option<CalendarEvent> = None;
                let mut removed_event_id: Option<String> = None;
                if req.remove_event {
                    engine.store.delete_event(&ev.id)?;
                    engine.events.retain(|e| e.id != ev.id);
                    engine.bump_events_rev();
                    for todo in &mut engine.todos {
                        if todo.scheduled_event_id.as_deref() == Some(ev.id.as_str()) {
                            todo.scheduled_event_id = None;
                            engine.store.upsert_todo(todo)?;
                        }
                    }
                    removed_event_id = Some(ev.id.clone());
                    removed_event = Some(ev);
                }

                engine.todos.insert(0, created_todo.clone());
                engine.bump_todos_rev();
                engine.history.push(UndoAction::ConvertEventToTodo {
                    label: if removed_event.is_some() {
                        "转为待办"
                    } else {
                        "复制为待办"
                    },
                    removed_event,
                    created_todo: created_todo.clone(),
                });

                let resp = ConvertEventToTodoResp {
                    ok: true,
                    todo: created_todo,
                    removed_event_id,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }

        // ── History ──
        "undo" => {
            let req: HistoryReq = parse_optional_req(payload)?;
            with_engine(|engine| {
                let lang = req.lang.unwrap_or(engine.prefs.lang);
                let Some(action) = engine.history.pop_undo() else {
                    let resp = HistoryResp {
                        ok: true,
                        applied: false,
                        label: String::new(),
                        events: &engine.events,
                        todos: &engine.todos,
                        can_undo: engine.history.can_undo(),
                        can_redo: engine.history.can_redo(),
                        events_rev: engine.events_rev,
                        todos_rev: engine.todos_rev,
                    };
                    return serde_json::to_string(&resp).map_err(|e| e.to_string());
                };
                let raw_label = action.label().to_string();
                apply_undo_action(engine, action)?;
                engine.bump_events_rev();
                engine.bump_todos_rev();
                let resp = HistoryResp {
                    ok: true,
                    applied: true,
                    label: localize_action_label(lang, &raw_label).to_string(),
                    events: &engine.events,
                    todos: &engine.todos,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "redo" => {
            let req: HistoryReq = parse_optional_req(payload)?;
            with_engine(|engine| {
                let lang = req.lang.unwrap_or(engine.prefs.lang);
                let Some(action) = engine.history.pop_redo() else {
                    let resp = HistoryResp {
                        ok: true,
                        applied: false,
                        label: String::new(),
                        events: &engine.events,
                        todos: &engine.todos,
                        can_undo: engine.history.can_undo(),
                        can_redo: engine.history.can_redo(),
                        events_rev: engine.events_rev,
                        todos_rev: engine.todos_rev,
                    };
                    return serde_json::to_string(&resp).map_err(|e| e.to_string());
                };
                let raw_label = action.label().to_string();
                apply_redo_action(engine, action)?;
                engine.bump_events_rev();
                engine.bump_todos_rev();
                let resp = HistoryResp {
                    ok: true,
                    applied: true,
                    label: localize_action_label(lang, &raw_label).to_string(),
                    events: &engine.events,
                    todos: &engine.todos,
                    can_undo: engine.history.can_undo(),
                    can_redo: engine.history.can_redo(),
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }

        // ── Layout (0 DB I/O) ──
        "layout_adaptive" => {
            let req: LayoutAdaptiveReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad layout_adaptive: {e}"))?;
            with_engine(|engine| {
                let visible = filter_visible_events(&engine.events, &req.hidden_colors);
                let day_end_hour = req
                    .day_end_hour
                    .unwrap_or_else(|| engine.prefs.clamped_day_end_hour())
                    .clamp(24, MAX_DAY_END_HOUR);
                let day_end_mins = u16::from(day_end_hour) * 60;
                let (all_day, all_day_lanes) = layout_all_day(&visible, &req.days);
                let columns = layout_days_timed_adaptive_batch(
                    &visible,
                    &req.days,
                    req.focus_mask,
                    req.hour_height,
                    req.col_width,
                    day_end_mins,
                );
                let resp = LayoutAdaptiveResp {
                    ok: true,
                    all_day,
                    all_day_lanes,
                    columns,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "layout_month" => {
            let req: LayoutMonthReq =
                serde_json::from_str(payload).map_err(|e| format!("bad layout_month: {e}"))?;
            if !(1..=9999).contains(&req.year) {
                return Err(format!("invalid year: {} (expected 1..=9999)", req.year));
            }
            if !(1..=12).contains(&req.month) {
                return Err(format!("invalid month: {} (expected 1..=12)", req.month));
            }
            with_engine(|engine| {
                let visible = filter_visible_events(&engine.events, &req.hidden_colors);
                let grid = month_grid_dates(req.year, req.month);
                let weeks: Vec<MonthWeekLayout> = grid
                    .as_chunks::<7>()
                    .0
                    .iter()
                    .map(|&days| {
                        layout_month_week_with_sort(
                            &visible,
                            days,
                            req.focus_mask,
                            req.sort_order,
                        )
                    })
                    .collect();
                let resp = LayoutMonthResp { ok: true, weeks };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "year_index" => {
            let req: YearIndexReq =
                serde_json::from_str(payload).map_err(|e| format!("bad year_index: {e}"))?;
            if !(1..=9999).contains(&req.year) {
                return Err(format!("invalid year: {} (expected 1..=9999)", req.year));
            }
            with_engine(|engine| {
                let hidden_bits = hidden_color_bits(&req.hidden_colors);
                let cache_hit = engine.year_cache.as_ref().is_some_and(
                    |(y, fm, hb, rev, _)| {
                        *y == req.year
                            && *fm == req.focus_mask
                            && *hb == hidden_bits
                            && *rev == engine.events_rev
                    },
                );
                if !cache_hit {
                    let visible = filter_visible_events(&engine.events, &req.hidden_colors);
                    let idx = build_year_index(req.year, &visible, req.focus_mask);
                    engine.year_cache = Some((
                        req.year,
                        req.focus_mask,
                        hidden_bits,
                        engine.events_rev,
                        idx,
                    ));
                }
                let index = &engine.year_cache.as_ref().unwrap().4;
                let resp = YearIndexResp { ok: true, index };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "events_for_day" => {
            let req: EventsForDayReq =
                serde_json::from_str(payload).map_err(|e| format!("bad events_for_day: {e}"))?;
            with_engine(|engine| {
                let visible = filter_visible_events(&engine.events, &req.hidden_colors);
                let events = events_for_day_sorted(&visible, req.day, req.sort_order);
                let resp = EventsForDayResp { ok: true, events };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "lunar_labels" => {
            let req: LunarLabelsReq =
                serde_json::from_str(payload).map_err(|e| format!("bad lunar_labels: {e}"))?;
            let labels = req
                .days
                .into_iter()
                .map(|d| lunar_short_label(d, req.lang))
                .collect();
            let resp = LunarLabelsResp { ok: true, labels };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }

        // ── NLP (0 DB I/O for solve) ──
        "parse_solve_nl" => {
            let req: ParseSolveNlReq =
                serde_json::from_str(payload).map_err(|e| format!("bad parse_solve_nl: {e}"))?;
            let mut spec = parse_nl_schedule_at(&req.input, req.today, req.now_mins, req.lang);
            if let Some(target) = req.target {
                spec.target = target;
                if target == NlTargetKind::Todo {
                    spec.all_day = false;
                }
            }
            if let Some(ds) = req.day_soft {
                spec.day_soft = ds;
            }
            if let Some(ts) = req.time_soft {
                spec.time_soft = ts;
            }
            if let Some(d) = req.duration_mins {
                spec.duration_mins = d.clamp(15, 8 * 60);
                spec.has_explicit_duration = true;
            }
            if let Some(pm) = req.prep_mins {
                spec.prep_mins = pm.filter(|&v| v > 0).map(|v| v.min(MAX_PREP_MINS));
                if spec.prep_mins.is_none() {
                    spec.prep_kind = PrepKind::None;
                } else if spec.prep_kind == PrepKind::None {
                    spec.prep_kind = PrepKind::Prep;
                }
            }
            if let Some(pk) = req.prep_kind {
                spec.prep_kind = pk;
                if pk == PrepKind::None {
                    spec.prep_mins = None;
                }
            }
            if let Some(fm) = req.followup_mins {
                spec.followup_mins = fm.filter(|&v| v > 0);
            }
            if let Some(ad) = req.all_day
                && spec.target == NlTargetKind::Event {
                    spec.all_day = ad;
                }
            if spec.target == NlTargetKind::Event && spec.all_day {
                spec.time = None;
                spec.prep_mins = None;
                spec.prep_kind = PrepKind::None;
                spec.followup_mins = None;
            }
            if spec.target == NlTargetKind::Todo {
                spec.all_day = false;
            }
            if let Some(col) = req.color {
                spec.color = col;
                spec.has_explicit_color = true;
            }
            if let Some(rec) = req.recurrence {
                spec.recurrence = rec;
                if !rec.is_recurring() {
                    spec.recurrence_rule = None;
                }
            }
            if let Some(rule_opt) = req.recurrence_rule {
                spec.recurrence_rule = if spec.recurrence.is_recurring() {
                    rule_opt.and_then(RecurrenceRule::normalized)
                } else {
                    None
                };
            }

            with_engine(|engine| {
                let visible = filter_visible_events(&engine.events, &req.hidden_colors);
                let candidates = if req.input.trim().is_empty() {
                    Vec::new()
                } else {
                    solve_candidates(
                        &spec,
                        &req.visible_days,
                        &visible,
                        req.today,
                        req.now_mins,
                        req.lang,
                    )
                };
                let resp = ParseSolveNlResp {
                    ok: true,
                    spec,
                    candidates,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "commit_nl" | "commit_nl_candidate" => {
            let req: CommitNlReq =
                serde_json::from_str(payload).map_err(|e| format!("bad commit_nl: {e}"))?;
            with_engine(|engine| commit_nl_inner(engine, req))
        }

        // ── Backup & Sync ──
        "load_backup_config" => with_engine(|engine| {
            let resp = LoadBackupConfigResp {
                ok: true,
                config: engine.store.load_backup_config(),
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }),
        "save_backup_config" => {
            let req: SaveBackupConfigReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad save_backup_config: {e}"))?;
            with_engine(|engine| {
                engine.store.save_backup_config(&req.config);
                Ok(r#"{"ok":true}"#.to_string())
            })
        }
        "backup_fingerprint" => with_engine(|engine| {
            let fp = compute_data_fingerprint(&engine.events, &engine.todos);
            let resp = BackupFingerprintResp {
                ok: true,
                fingerprint: format!("{fp:016x}"),
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }),
        "backup_export" => {
            let req: BackupExportReq = parse_optional_req(payload)?;
            with_engine(|engine| {
                let dev = req.device_name.as_deref().unwrap_or("");
                let screen_time = if req.include_screen_time {
                    engine.store.load_screen_time_snapshot().map(|(st, _)| st)
                } else {
                    None
                };
                let env = build_backup_envelope_with_screen_time(
                    &engine.events,
                    &engine.todos,
                    &engine.prefs,
                    dev,
                    screen_time,
                )?;
                let json = serialize_backup_envelope(&env)?;
                let has_screen_time = env.screen_time.is_some();
                let resp = BackupExportResp {
                    ok: true,
                    json,
                    checksum: env.checksum,
                    events_count: env.stats.events_count,
                    todos_count: env.stats.todos_count,
                    exported_at: env.exported_at,
                    has_screen_time,
                    screen_time_checksum: env.screen_time_checksum,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "backup_inspect" => {
            let req: BackupInspectReq =
                serde_json::from_str(payload).map_err(|e| format!("bad backup_inspect: {e}"))?;
            let env = parse_and_verify_backup(&req.raw)?;
            let has_screen_time = env.screen_time.is_some();
            let screen_time_days = env
                .screen_time
                .as_ref()
                .map_or(0, |st| st.summaries.len().max(st.days.len()));
            let resp = BackupInspectResp {
                ok: true,
                schema_version: env.schema_version,
                exported_at: env.exported_at,
                device_name: env.device_name,
                checksum: env.checksum,
                events_count: env.stats.events_count,
                todos_count: env.stats.todos_count,
                has_screen_time,
                screen_time_days,
                screen_time_checksum: env.screen_time_checksum,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "backup_restore" => {
            let req: BackupRestoreReq =
                serde_json::from_str(payload).map_err(|e| format!("bad backup_restore: {e}"))?;
            let env = parse_and_verify_backup(&req.raw)?;
            let mode = match req.mode {
                RestoreModeReq::Merge => RestoreMode::Merge,
                RestoreModeReq::Replace => RestoreMode::Replace,
            };
            with_engine(|engine| {
                let safety_path = if let Some(dir) = req
                    .safety_backup_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(write_pre_restore_safety_snapshot(
                        engine,
                        dir,
                        req.device_name.as_deref(),
                    )?)
                } else {
                    None
                };

                let (restored_events, restored_todos) =
                    engine.store.apply_backup_restore(&env, mode)?;

                if env.screen_time.is_some() {
                    engine.bump_screen_time_rev();
                }
                let has_screen_time = engine.store.load_screen_time_meta().is_some();

                engine.events = engine.store.load_events();
                engine.todos = engine.store.load_todos();
                let (prefs, raw_extra) = load_prefs_and_extra(&engine.store);
                engine.prefs = prefs;
                engine.raw_prefs_extra = raw_extra;
                engine.history = HistoryStack::new();
                engine.year_cache = None;
                engine.bump_events_rev();
                engine.bump_todos_rev();

                let merged_prefs = prefs_to_merged_value(&engine.prefs, &engine.raw_prefs_extra)?;
                let resp = BackupRestoreResp {
                    ok: true,
                    restored_events,
                    restored_todos,
                    safety_path,
                    events: &engine.events,
                    todos: &engine.todos,
                    prefs: merged_prefs,
                    can_undo: false,
                    can_redo: false,
                    events_rev: engine.events_rev,
                    todos_rev: engine.todos_rev,
                    screen_time_rev: engine.screen_time_rev,
                    has_screen_time,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "backup_gfs_prune" => {
            let req: BackupGfsPruneReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad backup_gfs_prune: {e}"))?;
            let slots: Vec<SnapshotSlot> = req
                .slots
                .into_iter()
                .map(|s| SnapshotSlot {
                    id: s.id,
                    created_at_utc: s.created_at_utc,
                    is_safety: s.is_safety,
                })
                .collect();
            let now = req.now_utc.unwrap_or_else(Utc::now);
            let pruned_ids = select_gfs_prune_ids(&slots, now);
            let resp = BackupGfsPruneResp {
                ok: true,
                pruned_ids,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "backup_save_sync_base" => {
            let req: BackupSaveSyncBaseReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad backup_save_sync_base: {e}"))?;
            let parsed_env = if req.rev > 0 {
                if let Some(raw) = req.raw.as_deref().filter(|s| !s.trim().is_empty()) {
                    Some(parse_and_verify_backup(raw)?)
                } else {
                    None
                }
            } else {
                None
            };
            with_engine(|engine| {
                if req.rev > 0 {
                    let base = if let Some(env) = parsed_env {
                        SyncBaseSnapshot {
                            rev: req.rev,
                            events: env.data.events,
                            todos: env.data.todos,
                        }
                    } else {
                        SyncBaseSnapshot {
                            rev: req.rev,
                            events: engine.events.clone(),
                            todos: engine.todos.clone(),
                        }
                    };
                    engine.store.save_sync_base(&base);
                } else {
                    engine.store.clear_sync_base();
                }
                let resp = BackupSaveSyncBaseResp {
                    ok: true,
                    data: BackupSaveSyncBaseData { saved_rev: req.rev },
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "backup_diff" => {
            let req: BackupDiffReq =
                serde_json::from_str(payload).map_err(|e| format!("bad backup_diff: {e}"))?;
            let remote_env = parse_and_verify_backup(&req.remote_raw)?;
            with_engine(|engine| {
                let cfg = engine.store.load_backup_config();
                let eff_last_rev = req.last_remote_rev.unwrap_or(cfg.last_remote_rev);
                let eff_local_ts = req.local_edit_ts.unwrap_or(cfg.last_local_edit_ts);
                let base = engine
                    .store
                    .load_sync_base()
                    .filter(|b| eff_last_rev > 0 && b.rev == eff_last_rev);
                let report = compute_sync_diff(
                    base.as_ref(),
                    &engine.events,
                    &engine.todos,
                    eff_local_ts,
                    &remote_env,
                    req.remote_rev,
                    eff_last_rev,
                );
                let resp = BackupDiffResp {
                    ok: true,
                    data: report,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "backup_resolve_conflict" => {
            let req: BackupResolveConflictReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad backup_resolve_conflict: {e}"))?;
            let remote_env = parse_and_verify_backup(&req.remote_raw)?;
            with_engine(|engine| {
                let cfg = engine.store.load_backup_config();
                let eff_last_rev = req.last_remote_rev.unwrap_or(cfg.last_remote_rev);
                let eff_local_ts = req.local_edit_ts.unwrap_or(cfg.last_local_edit_ts);
                let base = engine
                    .store
                    .load_sync_base()
                    .filter(|b| eff_last_rev > 0 && b.rev == eff_last_rev);
                let diff = compute_sync_diff(
                    base.as_ref(),
                    &engine.events,
                    &engine.todos,
                    eff_local_ts,
                    &remote_env,
                    req.remote_rev,
                    eff_last_rev,
                );
                let resolved = apply_sync_resolution(
                    base.as_ref(),
                    &engine.events,
                    &engine.todos,
                    &engine.prefs,
                    &remote_env,
                    &diff,
                    &req.resolution,
                );

                let existing_st = engine.store.load_screen_time_snapshot().map(|(st, _)| st);
                let merged_st = match req.resolution.global_override {
                    Some(GlobalResolutionOverride::UseAllLocal) => existing_st,
                    Some(GlobalResolutionOverride::UseAllRemote) => {
                        remote_env.screen_time.clone().or(existing_st)
                    }
                    None => match (existing_st, remote_env.screen_time.as_ref()) {
                        (Some(local_st), Some(remote_st)) => {
                            Some(merge_screen_time_snapshots(&local_st, remote_st))
                        }
                        (None, Some(remote_st)) => Some(remote_st.clone()),
                        (Some(local_st), None) => Some(local_st),
                        (None, None) => None,
                    },
                };

                let dev_name = req
                    .device_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(cfg.device_name.as_str());

                let safety_path = if let Some(dir) = req
                    .safety_backup_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !engine.events.is_empty() || !engine.todos.is_empty() {
                        Some(write_pre_restore_safety_snapshot(
                            engine,
                            dir,
                            Some(dev_name),
                        )?)
                    } else {
                        None
                    }
                } else {
                    None
                };

                let commit_env = build_backup_envelope_with_screen_time(
                    &resolved.events,
                    &resolved.todos,
                    &resolved.prefs,
                    dev_name,
                    merged_st,
                )?;
                let (restored_events, restored_todos) =
                    engine.store.apply_backup_restore(&commit_env, RestoreMode::Replace)?;

                if commit_env.screen_time.is_some() {
                    engine.bump_screen_time_rev();
                }
                let has_screen_time = engine.store.load_screen_time_meta().is_some();

                engine.events = engine.store.load_events();
                engine.todos = engine.store.load_todos();
                let (prefs, raw_extra) = load_prefs_and_extra(&engine.store);
                engine.prefs = prefs;
                engine.raw_prefs_extra = raw_extra;
                engine.history = HistoryStack::new();
                engine.year_cache = None;
                engine.bump_events_rev();
                engine.bump_todos_rev();

                let fingerprint = format!(
                    "{:016x}",
                    compute_data_fingerprint(&engine.events, &engine.todos)
                );
                let remote_fingerprint = format!(
                    "{:016x}",
                    compute_data_fingerprint(&remote_env.data.events, &remote_env.data.todos)
                );
                let export_env = build_backup_envelope_with_screen_time(
                    &engine.events,
                    &engine.todos,
                    &engine.prefs,
                    dev_name,
                    commit_env.screen_time,
                )?;
                let screen_time_checksum = export_env.screen_time_checksum.clone();
                let export_json = serialize_backup_envelope(&export_env)?;
                let merged_prefs = prefs_to_merged_value(&engine.prefs, &engine.raw_prefs_extra)?;

                let resp = BackupResolveConflictResp {
                    ok: true,
                    data: BackupResolveConflictData {
                        restored_events,
                        restored_todos,
                        safety_path,
                        events: &engine.events,
                        todos: &engine.todos,
                        prefs: merged_prefs,
                        can_undo: false,
                        can_redo: false,
                        events_rev: engine.events_rev,
                        todos_rev: engine.todos_rev,
                        screen_time_rev: engine.screen_time_rev,
                        has_screen_time,
                        fingerprint,
                        remote_fingerprint,
                        export_json,
                        screen_time_checksum,
                    },
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }

        // ── Pure Parsers (0 Network) & Google Config ──
        "weather_parse_cities" => {
            let req: WeatherParseCitiesReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad weather_parse_cities: {e}"))?;
            let cities = parse_xiaomi_city_search(&req.raw)?;
            let resp = WeatherParseCitiesResp { ok: true, cities };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "weather_parse_forecast" => {
            let req: WeatherParseForecastReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad weather_parse_forecast: {e}"))?;
            let days = parse_xiaomi_forecast(&req.raw, req.today)?;
            let resp = WeatherParseForecastResp { ok: true, days };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "updater_parse_release" => {
            let req: UpdaterParseReleaseReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad updater_parse_release: {e}"))?;
            let platform = match req.platform.as_deref().map(str::trim) {
                Some(p) if p.eq_ignore_ascii_case("android") => ReleasePlatform::Android,
                Some(p) if p.eq_ignore_ascii_case("ios") => ReleasePlatform::Ios,
                _ => ReleasePlatform::Windows,
            };
            let release = parse_github_release_json_for(&req.raw, platform)?;
            let has_update = is_newer_version(&req.current_version, &release.version);
            let is_trusted_url = release
                .download_url
                .as_deref()
                .map(is_trusted_download_url)
                .unwrap_or_else(|| is_trusted_download_url(&release.html_url));
            let note_blocks = parse_release_notes(&release.body);
            let resp = UpdaterParseReleaseResp {
                ok: true,
                has_update,
                is_trusted_url,
                release,
                note_blocks,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "updater_bundled_notes" => {
            let req: UpdaterBundledNotesReq = parse_optional_req(payload)?;
            let (title, md) = bundled_release_notes(req.lang);
            let blocks = parse_release_notes(md);
            let resp = UpdaterBundledNotesResp {
                ok: true,
                title,
                blocks,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "ics_parse_and_apply" => {
            let req: IcsParseAndApplyReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad ics_parse_and_apply: {e}"))?;
            if !is_ics_complete(&req.raw) {
                return Err("incomplete ICS payload: missing END:VCALENDAR".to_string());
            }
            let source_tag = format!("ics:{}", req.feed_id);
            let parsed = parse_ics_events_with_source(&req.raw, &source_tag, req.color);
            with_engine(|engine| {
                let delete_ids: Vec<String> = {
                    let new_ids: HashSet<&str> = parsed.iter().map(|e| e.id.as_str()).collect();
                    engine
                        .events
                        .iter()
                        .filter(|e| {
                            e.external_source.as_deref() == Some(source_tag.as_str())
                                && !new_ids.contains(e.id.as_str())
                        })
                        .map(|e| e.id.clone())
                        .collect()
                };

                engine.store.apply_event_batch(&parsed, &delete_ids)?;

                if !delete_ids.is_empty() {
                    let del_set: HashSet<&str> =
                        delete_ids.iter().map(String::as_str).collect();
                    engine.events.retain(|e| !del_set.contains(e.id.as_str()));
                }
                let upserted = parsed.len();
                let deleted = delete_ids.len();
                for ev in parsed {
                    engine.upsert_event_in_mem(ev);
                }
                engine.bump_events_rev();

                let resp = IcsParseAndApplyResp {
                    ok: true,
                    upserted,
                    deleted,
                    events_rev: engine.events_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "ics_export" => with_engine(|engine| {
            let resp = IcsExportResp {
                ok: true,
                ics: export_events_to_ics(&engine.events),
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }),
        "load_google_config" => with_engine(|engine| {
            let resp = LoadGoogleConfigResp {
                ok: true,
                config: engine.store.load_google_config(),
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }),
        "save_google_config" => {
            let req: SaveGoogleConfigReq = serde_json::from_str(payload)
                .map_err(|e| format!("bad save_google_config: {e}"))?;
            with_engine(|engine| {
                engine.store.save_google_config(&req.config);
                Ok(r#"{"ok":true}"#.to_string())
            })
        }

        // ── Lazy Screen Time (FFI 1.1) ──
        "st_meta" => {
            let req: StMetaReq = parse_optional_req(payload)?;
            with_engine(|engine| {
                let lang = req.lang.unwrap_or(engine.prefs.lang);
                engine.ensure_st_meta_cache();
                let meta_opt = engine.st_meta_cache.as_ref().and_then(|(_, m)| m.as_ref());
                let resp = match meta_opt {
                    Some(meta) => StMetaResp {
                        ok: true,
                        has_data: true,
                        exported_at: Some(meta.exported_at.clone()),
                        source_device: Some(meta.source_device.clone()),
                        checksum: Some(meta.checksum.clone()),
                        total_days: meta.total_days,
                        detail_days: meta.detail_days,
                        earliest_date: meta.earliest_date,
                        latest_date: meta.latest_date,
                        latest_detail_date: meta.latest_detail_date,
                        categories: meta
                            .categories
                            .iter()
                            .map(|c| StMetaCategoryResp {
                                id: c.id.clone(),
                                name: localize_category_name(&c.id, &c.name, lang),
                                color_hex: c.color,
                            })
                            .collect(),
                        screen_time_rev: engine.screen_time_rev,
                    },
                    None => StMetaResp {
                        ok: true,
                        has_data: false,
                        exported_at: None,
                        source_device: None,
                        checksum: None,
                        total_days: 0,
                        detail_days: 0,
                        earliest_date: None,
                        latest_date: None,
                        latest_detail_date: None,
                        categories: Vec::new(),
                        screen_time_rev: engine.screen_time_rev,
                    },
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "st_range_days" => {
            let req: StRangeDaysReq =
                serde_json::from_str(payload).map_err(|e| format!("bad st_range_days: {e}"))?;
            if req.end_date < req.start_date {
                return Err("invalid date range: end_date must be >= start_date".to_string());
            }
            let span = (req.end_date - req.start_date).num_days();
            if span > 31 {
                return Err(format!(
                    "date range too large for st_range_days: {span} days (max 31)"
                ));
            }
            with_engine(|engine| {
                let lang = req.lang.unwrap_or(engine.prefs.lang);
                let bucket_mins = req.bucket_mins.unwrap_or(15);
                let merge_gap_mins = req.merge_gap_mins.unwrap_or(2);
                let max_lanes = req.max_lanes.unwrap_or(4);
                engine.ensure_st_meta_cache();
                if engine
                    .st_meta_cache
                    .as_ref()
                    .and_then(|(_, m)| m.as_ref())
                    .is_none()
                {
                    let resp = StRangeDaysResp {
                        ok: true,
                        screen_time_rev: engine.screen_time_rev,
                        days: Vec::new(),
                    };
                    return serde_json::to_string(&resp).map_err(|e| e.to_string());
                }

                // Promote already-cached dates in range to most-recent and find missing span.
                let mut missing_start: Option<NaiveDate> = None;
                let mut missing_end: Option<NaiveDate> = None;
                let mut cur = req.start_date;
                while cur <= req.end_date {
                    if let Some(pos) = engine.st_day_cache.iter().position(|(cd, _)| *cd == cur) {
                        let entry = engine.st_day_cache.remove(pos);
                        engine.st_day_cache.push(entry);
                    } else {
                        missing_start = Some(missing_start.map_or(cur, |s| s.min(cur)));
                        missing_end = Some(missing_end.map_or(cur, |e| e.max(cur)));
                    }
                    let Some(next) = cur.succ_opt() else {
                        break;
                    };
                    cur = next;
                }

                if let (Some(ms), Some(me)) = (missing_start, missing_end) {
                    let fetched = engine.store.load_screen_time_days(ms, me);
                    let mut fetched_iter = fetched.into_iter().peekable();
                    let mut d = ms;
                    while d <= me {
                        while fetched_iter.peek().is_some_and(|row| row.date < d) {
                            fetched_iter.next();
                        }
                        let opt_day = if fetched_iter.peek().is_some_and(|row| row.date == d) {
                            fetched_iter.next()
                        } else {
                            None
                        };
                        if let Some(pos) = engine.st_day_cache.iter().position(|(cd, _)| *cd == d) {
                            engine.st_day_cache.remove(pos);
                        }
                        engine.st_day_cache.push((d, opt_day));
                        if engine.st_day_cache.len() > MAX_ST_DAY_CACHE {
                            engine.st_day_cache.remove(0);
                        }
                        let Some(next) = d.succ_opt() else {
                            break;
                        };
                        d = next;
                    }
                }

                let meta = engine
                    .st_meta_cache
                    .as_ref()
                    .and_then(|(_, m)| m.as_ref())
                    .unwrap();
                let mut days = Vec::new();
                let mut d = req.start_date;
                while d <= req.end_date {
                    if let Some((_, Some(day))) =
                        engine.st_day_cache.iter().find(|(cd, _)| *cd == d)
                    {
                        days.push(reconstruct_day_view(
                            meta,
                            day,
                            bucket_mins,
                            merge_gap_mins,
                            max_lanes,
                            lang,
                        ));
                    }
                    let Some(next) = d.succ_opt() else {
                        break;
                    };
                    d = next;
                }

                let resp = StRangeDaysResp {
                    ok: true,
                    screen_time_rev: engine.screen_time_rev,
                    days,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "st_summaries" => {
            let req: StSummariesReq =
                serde_json::from_str(payload).map_err(|e| format!("bad st_summaries: {e}"))?;
            if req.end_date < req.start_date {
                return Err("invalid date range: end_date must be >= start_date".to_string());
            }
            let span = (req.end_date - req.start_date).num_days();
            if span > 400 {
                return Err(format!(
                    "date range too large for st_summaries: {span} days (max 400)"
                ));
            }
            with_engine(|engine| {
                let lang = req.lang.unwrap_or(engine.prefs.lang);
                engine.ensure_st_meta_cache();
                let Some(meta) = engine.st_meta_cache.as_ref().and_then(|(_, m)| m.as_ref()) else {
                    let resp = StSummariesResp {
                        ok: true,
                        screen_time_rev: engine.screen_time_rev,
                        days: Vec::new(),
                    };
                    return serde_json::to_string(&resp).map_err(|e| e.to_string());
                };
                let raw_summaries = engine
                    .store
                    .load_screen_time_summaries(req.start_date, req.end_date);
                let days = raw_summaries
                    .iter()
                    .map(|s| reconstruct_summary_view(meta, s, lang))
                    .collect();
                let resp = StSummariesResp {
                    ok: true,
                    screen_time_rev: engine.screen_time_rev,
                    days,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        "st_clear" => {
            let _req: EmptyReq = parse_optional_req(payload)?;
            with_engine(|engine| {
                engine.store.clear_screen_time()?;
                engine.bump_screen_time_rev();
                let resp = StClearResp {
                    ok: true,
                    screen_time_rev: engine.screen_time_rev,
                };
                serde_json::to_string(&resp).map_err(|e| e.to_string())
            })
        }
        _ => Err(format!("unknown method: {method}")),
    }
}

fn commit_nl_inner(engine: &mut FfiEngine, req: CommitNlReq) -> Result<String, String> {
    let (untitled, fu_suf) = match req.lang {
        AppLang::Zh => ("未命名", "收尾"),
        AppLang::Ja => ("無題", "振り返り"),
    };
    let title = if req.spec.title.trim().is_empty() {
        untitled.to_string()
    } else {
        req.spec.title.clone()
    };
    let notes = req.spec.composed_notes(req.lang);

    if req.spec.target == NlTargetKind::Todo {
        let todo_id = format!("todo-{}", uuid::Uuid::new_v4().simple());
        let linked_event = req.candidate.as_ref().map(|c| CalendarEvent {
            id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
            title: title.clone(),
            notes: notes.clone(),
            start_date: c.date,
            end_date: c.date,
            all_day: false,
            start_min: c.start_min,
            end_min: c.end_min,
            color: req.spec.color,
            recurrence: req.spec.recurrence,
            todo_id: Some(todo_id.clone()),
            completed: false,
            secondary: req.secondary,
            icon: req.icon.clone(),
            solid_accent: req.solid_accent,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: req.striped,
            external_source: None,
            external_id: None,
            recurrence_rule: if req.spec.recurrence.is_recurring() {
                req.spec
                    .recurrence_rule
                    .clone()
                    .and_then(RecurrenceRule::normalized)
            } else {
                None
            },
            recurrence_parent_id: None,
            original_start_date: None,
        });

        let due_date = if req.spec.no_date {
            None
        } else {
            req.candidate.as_ref().map(|c| c.date).or(req.spec.date)
        };
        let todo = TodoItem {
            id: todo_id,
            title,
            notes,
            due_date,
            priority: req.spec.priority.unwrap_or(1),
            color: req.spec.color,
            completed: false,
            scheduled_event_id: linked_event.as_ref().map(|e| e.id.clone()),
            created_at_ms: Local::now().timestamp_millis(),
        };

        let mut created_events = Vec::new();
        if let Some(ev) = linked_event.clone() {
            engine.store.upsert_event(&ev)?;
            engine.upsert_event_in_mem(ev.clone());
            engine.bump_events_rev();
            created_events.push(ev);
        }
        engine.store.upsert_todo(&todo)?;
        engine.todos.insert(0, todo.clone());
        engine.bump_todos_rev();

        engine.history.push(UndoAction::CreateTodo {
            label: if linked_event.is_some() {
                "自然语言创建并排期待办"
            } else {
                "自然语言新建待办"
            },
            created_todo: todo.clone(),
            linked_event,
        });

        let resp = CommitNlResp {
            ok: true,
            created: created_events.clone(),
            created_events,
            created_todo: Some(todo),
            can_undo: engine.history.can_undo(),
            can_redo: engine.history.can_redo(),
            events_rev: engine.events_rev,
            todos_rev: engine.todos_rev,
        };
        return serde_json::to_string(&resp).map_err(|e| e.to_string());
    }

    // Event branch (matches desktop commit_nl_candidate: attached prep_mins/prep_kind on main
    // event, and optional separate followup event if candidate.followup_slot is Some).
    let all_day = req.spec.all_day;
    let (ev_date, start_min, end_min, followup_slot) = match req.candidate {
        Some(cand) => (
            cand.date,
            if all_day { 0 } else { cand.start_min },
            if all_day { 0 } else { cand.end_min },
            if all_day { None } else { cand.followup_slot },
        ),
        None if all_day => {
            let d = req
                .spec
                .date
                .ok_or_else(|| "commit_nl requires candidate or all-day spec with date".to_string())?;
            (d, 0, 0, None)
        }
        None => return Err("commit_nl requires candidate for timed event".to_string()),
    };

    let attached_prep_mins = if all_day {
        0
    } else {
        req.spec.prep_mins.unwrap_or(0).min(MAX_PREP_MINS)
    };
    let attached_prep_kind = if attached_prep_mins == 0 {
        PrepKind::None
    } else {
        req.spec.prep_kind.or_default_prep()
    };

    let mut batch: Vec<CalendarEvent> = Vec::with_capacity(2);
    batch.push(CalendarEvent {
        id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
        title: title.clone(),
        notes,
        start_date: ev_date,
        end_date: ev_date,
        all_day,
        start_min,
        end_min,
        color: req.spec.color,
        recurrence: req.spec.recurrence,
        todo_id: None,
        completed: false,
        secondary: req.secondary,
        icon: req.icon,
        solid_accent: req.solid_accent,
        prep_mins: attached_prep_mins,
        prep_kind: attached_prep_kind,
        striped: req.striped,
        external_source: None,
        external_id: None,
        recurrence_rule: if req.spec.recurrence.is_recurring() {
            req.spec
                .recurrence_rule
                .clone()
                .and_then(RecurrenceRule::normalized)
        } else {
            None
        },
        recurrence_parent_id: None,
        original_start_date: None,
    });

    if let Some((fs, fe)) = followup_slot {
        batch.push(CalendarEvent {
            id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
            title: format!("{title} · {fu_suf}"),
            notes: String::new(),
            start_date: ev_date,
            end_date: ev_date,
            all_day: false,
            start_min: fs,
            end_min: fe,
            color: req.spec.color,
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

    for ev in &batch {
        engine.store.upsert_event(ev)?;
        engine.upsert_event_in_mem(ev.clone());
    }
    engine.bump_events_rev();
    engine.history.push(UndoAction::CreateBatch {
        label: "自然语言新建",
        created: batch.clone(),
    });

    let resp = CommitNlResp {
        ok: true,
        created: batch.clone(),
        created_events: batch,
        created_todo: None,
        can_undo: engine.history.can_undo(),
        can_redo: engine.history.can_redo(),
        events_rev: engine.events_rev,
        todos_rev: engine.todos_rev,
    };
    serde_json::to_string(&resp).map_err(|e| e.to_string())
}

fn apply_undo_action(engine: &mut FfiEngine, action: UndoAction) -> Result<(), String> {
    match action {
        UndoAction::UpsertEvent { before, after, .. } => match before {
            Some(prev) => {
                engine.store.upsert_event(&prev)?;
                engine.upsert_event_in_mem(prev.clone());
                if let Some(tid) = prev.todo_id.as_deref()
                    && let Some(todo) = engine.todos.iter_mut().find(|t| t.id == tid)
                        && todo.completed != prev.completed {
                            todo.completed = prev.completed;
                            engine.store.upsert_todo(todo)?;
                        }
            }
            None => {
                engine.store.delete_event(&after.id)?;
                engine.events.retain(|e| e.id != after.id);
                for todo in &mut engine.todos {
                    if todo.scheduled_event_id.as_deref() == Some(after.id.as_str()) {
                        todo.scheduled_event_id = None;
                        engine.store.upsert_todo(todo)?;
                    }
                }
            }
        },
        UndoAction::DeleteEvent { removed, .. } => {
            engine.store.upsert_event(&removed)?;
            engine.upsert_event_in_mem(removed.clone());
            if let Some(tid) = removed.todo_id.as_deref()
                && let Some(todo) = engine.todos.iter_mut().find(|t| t.id == tid)
                    && todo.scheduled_event_id.is_none() {
                        todo.scheduled_event_id = Some(removed.id.clone());
                        todo.completed = removed.completed;
                        engine.store.upsert_todo(todo)?;
                    }
        }
        UndoAction::CreateBatch { created, .. } => {
            for ev in created {
                engine.store.delete_event(&ev.id)?;
                engine.events.retain(|e| e.id != ev.id);
            }
        }
        UndoAction::ScheduleTodo {
            todo_before, event, ..
        } => {
            engine.store.delete_event(&event.id)?;
            engine.events.retain(|e| e.id != event.id);
            engine.store.upsert_todo(&todo_before)?;
            engine.upsert_todo_in_mem(todo_before, false);
        }
        UndoAction::DeleteTodo {
            removed_todo,
            linked_event,
            ..
        } => {
            let restored_todo_id = removed_todo.id.clone();
            let restored_sched_ev_id = removed_todo.scheduled_event_id.clone();
            engine.store.upsert_todo(&removed_todo)?;
            engine.upsert_todo_in_mem(removed_todo, true);
            if let Some(ev) = linked_event {
                engine.store.upsert_event(&ev)?;
                engine.upsert_event_in_mem(ev);
            } else if let Some(ev_id) = restored_sched_ev_id.as_deref()
                && let Some(ev) = engine.events.iter_mut().find(|e| e.id == ev_id)
                    && ev.todo_id.is_none() {
                        ev.todo_id = Some(restored_todo_id);
                        engine.store.upsert_event(ev)?;
                    }
        }
        UndoAction::UnscheduleTodo {
            todo_before,
            removed_event,
            ..
        } => {
            engine.store.upsert_event(&removed_event)?;
            engine.upsert_event_in_mem(removed_event);
            engine.store.upsert_todo(&todo_before)?;
            engine.upsert_todo_in_mem(todo_before, false);
        }
        UndoAction::ConvertEventToTodo {
            removed_event,
            created_todo,
            ..
        } => {
            engine.store.delete_todo(&created_todo.id)?;
            engine.todos.retain(|t| t.id != created_todo.id);
            if let Some(ev) = removed_event {
                let ev_id = ev.id.clone();
                let ev_todo_id = ev.todo_id.clone();
                let ev_completed = ev.completed;
                engine.store.upsert_event(&ev)?;
                engine.upsert_event_in_mem(ev);
                if let Some(tid) = ev_todo_id.as_deref()
                    && let Some(todo) = engine.todos.iter_mut().find(|t| t.id == tid)
                        && todo.scheduled_event_id.is_none() {
                            todo.scheduled_event_id = Some(ev_id);
                            todo.completed = ev_completed;
                            engine.store.upsert_todo(todo)?;
                        }
            }
        }
        UndoAction::CreateTodo {
            created_todo,
            linked_event,
            ..
        } => {
            engine.store.delete_todo(&created_todo.id)?;
            engine.todos.retain(|t| t.id != created_todo.id);
            if let Some(ev) = linked_event {
                engine.store.delete_event(&ev.id)?;
                engine.events.retain(|e| e.id != ev.id);
            }
        }
        UndoAction::MutateEventSet { before, after, .. } => {
            let before_ids: HashSet<&str> = before.iter().map(|e| e.id.as_str()).collect();
            let delete_ids: Vec<String> = after
                .iter()
                .filter(|e| !before_ids.contains(e.id.as_str()))
                .map(|e| e.id.clone())
                .collect();
            engine.store.apply_event_batch(&before, &delete_ids)?;
            if !delete_ids.is_empty() {
                let del_set: HashSet<&str> = delete_ids.iter().map(String::as_str).collect();
                engine.events.retain(|e| !del_set.contains(e.id.as_str()));
            }
            for ev in before {
                engine.upsert_event_in_mem(ev);
            }
        }
    }
    Ok(())
}

fn apply_redo_action(engine: &mut FfiEngine, action: UndoAction) -> Result<(), String> {
    match action {
        UndoAction::UpsertEvent { after, .. } => {
            engine.store.upsert_event(&after)?;
            engine.upsert_event_in_mem(after.clone());
            if let Some(tid) = after.todo_id.as_deref()
                && let Some(todo) = engine.todos.iter_mut().find(|t| t.id == tid)
                    && todo.completed != after.completed {
                        todo.completed = after.completed;
                        engine.store.upsert_todo(todo)?;
                    }
        }
        UndoAction::DeleteEvent { removed, .. } => {
            engine.store.delete_event(&removed.id)?;
            engine.events.retain(|e| e.id != removed.id);
            for todo in &mut engine.todos {
                if todo.scheduled_event_id.as_deref() == Some(removed.id.as_str()) {
                    todo.scheduled_event_id = None;
                    engine.store.upsert_todo(todo)?;
                }
            }
        }
        UndoAction::CreateBatch { created, .. } => {
            for ev in created {
                engine.store.upsert_event(&ev)?;
                engine.upsert_event_in_mem(ev);
            }
        }
        UndoAction::ScheduleTodo {
            todo_after, event, ..
        } => {
            engine.store.upsert_event(&event)?;
            engine.upsert_event_in_mem(event);
            engine.store.upsert_todo(&todo_after)?;
            engine.upsert_todo_in_mem(todo_after, false);
        }
        UndoAction::DeleteTodo {
            removed_todo,
            linked_event,
            ..
        } => {
            engine.store.delete_todo(&removed_todo.id)?;
            engine.todos.retain(|t| t.id != removed_todo.id);
            if let Some(ev) = linked_event {
                engine.store.delete_event(&ev.id)?;
                engine.events.retain(|e| e.id != ev.id);
            } else if let Some(ev_id) = removed_todo.scheduled_event_id.as_deref()
                && let Some(ev) = engine.events.iter_mut().find(|e| e.id == ev_id)
                    && ev.todo_id.as_deref() == Some(removed_todo.id.as_str()) {
                        ev.todo_id = None;
                        engine.store.upsert_event(ev)?;
                    }
        }
        UndoAction::UnscheduleTodo {
            todo_after,
            removed_event,
            ..
        } => {
            engine.store.delete_event(&removed_event.id)?;
            engine.events.retain(|e| e.id != removed_event.id);
            engine.store.upsert_todo(&todo_after)?;
            engine.upsert_todo_in_mem(todo_after, false);
        }
        UndoAction::ConvertEventToTodo {
            removed_event,
            created_todo,
            ..
        } => {
            if let Some(ev) = removed_event {
                engine.store.delete_event(&ev.id)?;
                engine.events.retain(|e| e.id != ev.id);
                for todo in &mut engine.todos {
                    if todo.scheduled_event_id.as_deref() == Some(ev.id.as_str()) {
                        todo.scheduled_event_id = None;
                        engine.store.upsert_todo(todo)?;
                    }
                }
            }
            engine.store.upsert_todo(&created_todo)?;
            engine.upsert_todo_in_mem(created_todo, true);
        }
        UndoAction::CreateTodo {
            created_todo,
            linked_event,
            ..
        } => {
            if let Some(ev) = linked_event {
                engine.store.upsert_event(&ev)?;
                engine.upsert_event_in_mem(ev);
            }
            engine.store.upsert_todo(&created_todo)?;
            engine.upsert_todo_in_mem(created_todo, true);
        }
        UndoAction::MutateEventSet { before, after, .. } => {
            let after_ids: HashSet<&str> = after.iter().map(|e| e.id.as_str()).collect();
            let delete_ids: Vec<String> = before
                .iter()
                .filter(|e| !after_ids.contains(e.id.as_str()))
                .map(|e| e.id.clone())
                .collect();
            engine.store.apply_event_batch(&after, &delete_ids)?;
            if !delete_ids.is_empty() {
                let del_set: HashSet<&str> = delete_ids.iter().map(String::as_str).collect();
                engine.events.retain(|e| !del_set.contains(e.id.as_str()));
            }
            for ev in after {
                engine.upsert_event_in_mem(ev);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use day0_core::model::{
        CardStyle, ColorScheme, GridScrollStep, MonthAdjacentEvents, MonthPastEvents,
        MonthScrollDirection, ScreenTimeRange, UiTheme, ViewMode,
    };

    static TEST_MUTEX: Mutex<()> = Mutex::new(());

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("day0_ffi_{tag}_{}", uuid::Uuid::new_v4().simple()));
            let _ = std::fs::create_dir_all(&dir);
            Self(dir)
        }

        fn db_path(&self) -> PathBuf {
            self.0.join("day0.db")
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            if let Ok(mut guard) = ENGINE.lock() {
                *guard = None;
            }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn call_json(method: &str, payload: serde_json::Value) -> serde_json::Value {
        let raw = dispatch(method, &payload.to_string()).unwrap_or_else(|e| {
            serde_json::json!({ "ok": false, "error": e }).to_string()
        });
        serde_json::from_str(&raw).expect("valid JSON response")
    }

    fn call_c_abi(method: Option<&str>, payload: Option<&str>) -> serde_json::Value {
        let m_c = method.map(|s| CString::new(s).unwrap());
        let p_c = payload.map(|s| CString::new(s).unwrap());
        let m_ptr = m_c.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
        let p_ptr = p_c.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
        let out_ptr = day0_call(m_ptr, p_ptr);
        assert!(!out_ptr.is_null());
        let json_str = unsafe { CStr::from_ptr(out_ptr) }
            .to_str()
            .expect("utf8 response")
            .to_string();
        day0_free_string(out_ptr);
        serde_json::from_str(&json_str).expect("valid JSON from C-ABI")
    }

    fn init_temp_db(dir: &TempTestDir) -> serde_json::Value {
        call_json(
            "init_db",
            serde_json::json!({ "path": dir.db_path().to_string_lossy() }),
        )
    }

    fn sample_event(
        id: &str,
        title: &str,
        date: NaiveDate,
        start_min: u16,
        end_min: u16,
        color: CalendarColor,
    ) -> CalendarEvent {
        CalendarEvent {
            id: id.to_string(),
            title: title.to_string(),
            notes: String::new(),
            start_date: date,
            end_date: date,
            all_day: false,
            start_min,
            end_min,
            color,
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
        }
    }

    #[test]
    fn c_abi_safety_null_unknown_bad_json_and_uninitialized_guard() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("c_abi");
        *ENGINE.lock().unwrap_or_else(|e| e.into_inner()) = None;

        // Freeing null pointer must be a safe no-op.
        day0_free_string(std::ptr::null_mut());

        // Null method pointer returns structured error.
        let r_null = call_c_abi(None, None);
        assert_eq!(r_null["ok"], false);
        assert!(r_null["error"].as_str().unwrap().contains("null"));

        // Uninitialized guard rejects DB-backed methods cleanly.
        let r_uninit = call_c_abi(Some("snapshot"), Some("{}"));
        assert_eq!(r_uninit["ok"], false);
        assert!(r_uninit["error"].as_str().unwrap().contains("not initialized"));

        // Unknown method returns error.
        let r_unknown = call_c_abi(Some("no_such_method"), Some("{}"));
        assert_eq!(r_unknown["ok"], false);
        assert!(r_unknown["error"].as_str().unwrap().contains("unknown method"));

        // Bad JSON returns error.
        let r_bad = call_c_abi(Some("init_db"), Some("{bad json"));
        assert_eq!(r_bad["ok"], false);

        // Null payload falls back to "{}" cleanly (fails missing required field, never panics).
        let r_null_payload = call_c_abi(Some("lunar_labels"), None);
        assert_eq!(r_null_payload["ok"], false);

        // Valid init_db + snapshot via C-ABI succeeds.
        let init_payload =
            serde_json::json!({ "path": dir.db_path().to_string_lossy() }).to_string();
        let r_init = call_c_abi(Some("init_db"), Some(&init_payload));
        assert_eq!(r_init["ok"], true);
        assert_eq!(r_init["events_rev"], 1);
        assert_eq!(r_init["todos_rev"], 1);

        let r_snap = call_c_abi(Some("snapshot"), Some("{}"));
        assert_eq!(r_snap["ok"], true);
        assert!(r_snap["events"].as_array().unwrap().len() >= 20);
        assert_eq!(r_snap["mobile_ui_state"], serde_json::json!({}));
    }

    #[test]
    fn lossless_save_prefs_preserves_desktop_fields_and_unknown_keys() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("prefs_merge");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let mut desktop_prefs = AppPrefs {
            days_count: 14,
            hour_height: 78.0,
            sidebar_open: true,
            todo_open: true,
            view_mode: ViewMode::Month,
            dark_mode: false,
            focus_mask: true,
            show_lunar: true,
            lang: AppLang::Ja,
            card_style: CardStyle::Mixed,
            color_scheme: ColorScheme::Apple,
            ui_theme: UiTheme::Glass,
            has_completed_onboarding: true,
            screen_time_enabled: false,
            grid_compare_screen_time: true,
            screen_time_range: ScreenTimeRange::Month,
            screen_time_bucket_mins: 30,
            st_bucket_auto: false,
            clipflow_data_dir: Some(r"D:\ClipFlowData".to_string()),
            st_day_fold_away: false,
            st_day_max_cols: 8,
            st_day_merge_mins: 15,
            day_end_hour: 26,
            grid_scroll_step: GridScrollStep::HalfPage,
            grid_past_events: MonthPastEvents::Dim,
            month_time_after_title: true,
            month_adjacent_events: MonthAdjacentEvents::Hide,
            month_past_events: MonthPastEvents::Gray,
            month_items_per_day: 6,
            month_sort_order: MonthSortOrder::Color,
            month_title_two_lines: false,
            month_scroll_direction: MonthScrollDirection::Horizontal,
            month_dark_days: std::collections::BTreeSet::new(),
            sharp_card_corners: true,
            card_time_at_bottom: true,
            weather_enabled: true,
            weather_city_name: "上海市".to_string(),
            weather_location_key: "weathercn:101020100".to_string(),
            weather_lat: "31.230".to_string(),
            weather_lon: "121.474".to_string(),
            day_icons: std::collections::BTreeMap::new(),
            auto_check_updates: false,
            skipped_update_version: "1.0.5".to_string(),
            last_seen_announcement_version: "1.0.0".to_string(),
        };
        desktop_prefs.month_dark_days.insert(d);
        desktop_prefs.day_icons.insert(d, "plane".to_string());

        let mut full_map = match serde_json::to_value(&desktop_prefs).unwrap() {
            serde_json::Value::Object(m) => m,
            _ => unreachable!(),
        };
        assert_eq!(full_map.len(), 44);
        full_map.insert(
            "future_desktop_flag".to_string(),
            serde_json::json!({ "beta": 42 }),
        );

        let save_full = call_json(
            "save_prefs",
            serde_json::json!({ "prefs": serde_json::Value::Object(full_map) }),
        );
        assert_eq!(save_full["ok"], true);

        // Non-object and type-mismatched patches must be rejected without mutating RAM.
        assert_eq!(
            call_json("save_prefs", serde_json::json!({ "prefs": [1, 2] }))["ok"],
            false
        );
        assert_eq!(
            call_json(
                "save_prefs",
                serde_json::json!({ "prefs": { "days_count": "invalid" } })
            )["ok"],
            false
        );

        // Mobile sends a partial 1-field patch + mobile_ui_state.
        let partial = call_json("save_prefs", serde_json::json!({ "prefs": { "dark_mode": true } }));
        assert_eq!(partial["ok"], true);
        assert_eq!(partial["prefs"]["dark_mode"], true);
        assert_eq!(partial["prefs"]["days_count"], 14);
        assert_eq!(partial["prefs"]["future_desktop_flag"]["beta"], 42);

        let ui_res = call_json(
            "save_mobile_ui_state",
            serde_json::json!({ "state": { "active_view": "week", "pinch_scale": 1.25 } }),
        );
        assert_eq!(ui_res["ok"], true);
        assert_eq!(call_json("flush", serde_json::json!({}))["ok"], true);

        // Reopen DB from disk and verify zero field loss.
        assert_eq!(init_temp_db(&dir)["ok"], true);
        let snap = call_json("snapshot", serde_json::json!({}));
        assert_eq!(snap["ok"], true);
        let p = &snap["prefs"];
        assert_eq!(p["dark_mode"], true);
        assert_eq!(p["days_count"], 14);
        assert_eq!(p["hour_height"], 78.0);
        assert_eq!(p["view_mode"], "month");
        assert_eq!(p["lang"], "ja");
        assert_eq!(p["card_style"], "mixed");
        assert_eq!(p["color_scheme"], "apple");
        assert_eq!(p["ui_theme"], "glass");
        assert_eq!(p["clipflow_data_dir"], r"D:\ClipFlowData");
        assert_eq!(p["day_end_hour"], 26);
        assert_eq!(p["sharp_card_corners"], true);
        assert_eq!(p["card_time_at_bottom"], true);
        assert_eq!(p["weather_city_name"], "上海市");
        assert_eq!(p["day_icons"]["2026-12-24"], "plane");
        assert_eq!(p["month_dark_days"], serde_json::json!(["2026-12-24"]));
        assert_eq!(p["skipped_update_version"], "1.0.5");
        assert_eq!(p["future_desktop_flag"]["beta"], 42);
        assert_eq!(snap["mobile_ui_state"]["active_view"], "week");
    }

    #[test]
    fn ten_colors_seven_fields_empty_icon_and_overnight_roundtrip() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("ten_colors");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d = NaiveDate::from_ymd_opt(2027, 3, 10).unwrap();
        let batch: Vec<CalendarEvent> = CalendarColor::ALL
            .iter()
            .enumerate()
            .map(|(i, &col)| {
                let mut ev = sample_event(
                    &format!("ev-col-{i}"),
                    &format!("Color {}", col.as_str()),
                    d,
                    9 * 60 + (i as u16) * 30,
                    9 * 60 + (i as u16) * 30 + 30,
                    col,
                );
                if i == 0 {
                    // Rich overnight 23:00..26:00 + all 7 schema fields + icon: Some("")
                    ev.start_min = 23 * 60;
                    ev.end_min = 26 * 60;
                    ev.icon = Some(String::new());
                    ev.solid_accent = true;
                    ev.prep_mins = 45;
                    ev.prep_kind = PrepKind::Drive;
                    ev.striped = true;
                    ev.external_source = Some("gcal:primary".to_string());
                    ev.external_id = Some("ext-overnight-01".to_string());
                } else if i == 1 {
                    ev.icon = Some("coffee".to_string());
                }
                ev
            })
            .collect();

        let res = call_json(
            "apply_event_batch",
            serde_json::json!({ "upserts": batch, "delete_ids": [] }),
        );
        assert_eq!(res["ok"], true);
        assert_eq!(call_json("flush", serde_json::json!({}))["ok"], true);

        // Reopen DB and verify roundtrip fidelity.
        assert_eq!(init_temp_db(&dir)["ok"], true);
        let snap = call_json("snapshot", serde_json::json!({}));
        let loaded: Vec<CalendarEvent> =
            serde_json::from_value(snap["events"].clone()).expect("events deserialize");

        for (i, &col) in CalendarColor::ALL.iter().enumerate() {
            let found = loaded
                .iter()
                .find(|e| e.id == format!("ev-col-{i}"))
                .unwrap_or_else(|| panic!("missing ev-col-{i}"));
            assert_eq!(found.color, col);
        }

        let rich = loaded.iter().find(|e| e.id == "ev-col-0").unwrap();
        assert_eq!(rich.start_min, 23 * 60);
        assert_eq!(rich.end_min, 26 * 60);
        assert_eq!(rich.icon.as_deref(), Some(""));
        assert!(rich.solid_accent);
        assert_eq!(rich.prep_mins, 45);
        assert_eq!(rich.prep_kind, PrepKind::Drive);
        assert!(rich.striped);
        assert_eq!(rich.external_source.as_deref(), Some("gcal:primary"));
        assert_eq!(rich.external_id.as_deref(), Some("ext-overnight-01"));

        let coffee = loaded.iter().find(|e| e.id == "ev-col-1").unwrap();
        assert_eq!(coffee.icon.as_deref(), Some("coffee"));

        let auto_icon = loaded.iter().find(|e| e.id == "ev-col-2").unwrap();
        assert_eq!(auto_icon.icon, None);
    }

    #[test]
    fn layout_adaptive_overnight_pinch_month_and_year_index_cache() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("layout");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d14 = NaiveDate::from_ymd_opt(2028, 6, 14).unwrap();
        let d15 = NaiveDate::from_ymd_opt(2028, 6, 15).unwrap();
        let d16 = NaiveDate::from_ymd_opt(2028, 6, 16).unwrap();

        let mut band = sample_event("ev-band", "Summer Trip", d14, 0, 0, CalendarColor::Amber);
        band.end_date = d16;
        band.all_day = true;
        let lunch = sample_event("ev-lunch", "Lunch", d15, 12 * 60, 13 * 60, CalendarColor::Mint);
        let review = sample_event("ev-review", "Review", d15, 13 * 60, 15 * 60, CalendarColor::Sky);
        let night = sample_event(
            "ev-night",
            "Late Deploy",
            d15,
            23 * 60,
            26 * 60,
            CalendarColor::Lavender,
        );

        call_json(
            "apply_event_batch",
            serde_json::json!({
                "upserts": [band, lunch, review, night],
                "delete_ids": []
            }),
        );

        // 24h mode splits 23:00..26:00 across d15 (23:00..24:00) and d16 (00:00..02:00).
        let split_24 = call_json(
            "layout_adaptive",
            serde_json::json!({
                "days": ["2028-06-15", "2028-06-16"],
                "hour_height": 60.0,
                "col_width": 300.0,
                "day_end_hour": 24
            }),
        );
        assert_eq!(split_24["ok"], true);
        assert!(split_24["all_day_lanes"].as_u64().unwrap() >= 1);
        let d15_cols = split_24["columns"][0].as_array().unwrap();
        let d16_cols = split_24["columns"][1].as_array().unwrap();
        assert!(d15_cols.iter().any(|b| b["start_min"] == 1380 && b["end_min"] == 1440));
        assert!(d16_cols.iter().any(|b| b["start_min"] == 0 && b["end_min"] == 120));

        // 26h mode keeps 23:00..26:00 intact on d15 with zero tail on d16.
        let ext_26 = call_json(
            "layout_adaptive",
            serde_json::json!({
                "days": ["2028-06-15", "2028-06-16"],
                "hour_height": 60.0,
                "col_width": 300.0,
                "day_end_hour": 26
            }),
        );
        let d15_ext = ext_26["columns"][0].as_array().unwrap();
        let d16_ext = ext_26["columns"][1].as_array().unwrap();
        assert!(d15_ext.iter().any(|b| b["start_min"] == 1380 && b["end_min"] == 1560));
        assert!(!d16_ext.iter().any(|b| b["start_min"] == 0 && b["end_min"] == 120));

        // Vertical pinch (hour_height = 26.0) clusters adjacent 12:00..13:00 and 13:00..15:00.
        let pinched = call_json(
            "layout_adaptive",
            serde_json::json!({
                "days": ["2028-06-15"],
                "hour_height": 26.0,
                "col_width": 300.0,
                "day_end_hour": 26
            }),
        );
        let p_blocks = pinched["columns"][0].as_array().unwrap();
        assert!(p_blocks.iter().any(|b| {
            b["kind"]["type"] == "cluster"
                && b["kind"]["count"] == 2
                && b["start_min"] == 12 * 60
                && b["end_min"] == 15 * 60
        }));

        // Month layout & events_for_day.
        let month = call_json(
            "layout_month",
            serde_json::json!({ "year": 2028, "month": 6, "sort_order": "time" }),
        );
        assert_eq!(month["ok"], true);
        assert!(month["weeks"].as_array().unwrap().len() >= 5);

        let day_list = call_json(
            "events_for_day",
            serde_json::json!({ "day": "2028-06-15", "sort_order": "title" }),
        );
        assert_eq!(day_list["ok"], true);
        let day_evs = day_list["events"].as_array().unwrap();
        assert_eq!(day_evs[0]["id"], "ev-band"); // all-day pinned first

        // Year index caching & invalidation via shrink_memory.
        let y1 = call_json("year_index", serde_json::json!({ "year": 2028 }));
        assert_eq!(y1["ok"], true);
        assert_eq!(y1["index"]["year"], 2028);
        assert!(y1["index"]["months"][5]["days"][14]["multi_day_band"].is_object());
        {
            let guard = ENGINE.lock().unwrap();
            assert!(guard.as_ref().unwrap().year_cache.is_some());
        }
        let y2 = call_json("year_index", serde_json::json!({ "year": 2028 }));
        assert_eq!(y1, y2);
        assert_eq!(call_json("shrink_memory", serde_json::json!({}))["ok"], true);
        {
            let guard = ENGINE.lock().unwrap();
            assert!(guard.as_ref().unwrap().year_cache.is_none());
        }
    }

    #[test]
    fn undo_redo_across_events_todos_schedule_unschedule_and_convert() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("undo_redo");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d = NaiveDate::from_ymd_opt(2027, 4, 2).unwrap();

        // 1. Upsert event (create + edit) -> undo -> redo
        let mut ev = sample_event("ev-u1", "Draft v1", d, 10 * 60, 11 * 60, CalendarColor::Sky);
        let r_create = call_json(
            "upsert_event",
            serde_json::json!({ "event": ev, "label": "新建日程" }),
        );
        assert_eq!(r_create["can_undo"], true);

        ev.title = "Draft v2".to_string();
        call_json(
            "upsert_event",
            serde_json::json!({ "event": ev, "label": "移动日程" }),
        );

        let u_edit = call_json("undo", serde_json::json!({ "lang": "ja" }));
        assert_eq!(u_edit["applied"], true);
        assert_eq!(u_edit["label"], "予定を移動");
        assert!(
            u_edit["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-u1" && e["title"] == "Draft v1")
        );

        let r_edit = call_json("redo", serde_json::json!({ "lang": "zh" }));
        assert_eq!(r_edit["applied"], true);
        assert_eq!(r_edit["label"], "移动日程");
        assert!(
            r_edit["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-u1" && e["title"] == "Draft v2")
        );

        // 2. Delete event -> undo restores -> redo deletes
        let del = call_json("delete_event", serde_json::json!({ "id": "ev-u1" }));
        assert_eq!(del["ok"], true);
        let u_del = call_json("undo", serde_json::json!({}));
        assert!(
            u_del["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-u1")
        );
        let r_del = call_json("redo", serde_json::json!({}));
        assert!(
            !r_del["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-u1")
        );

        // 3. Todo create -> schedule_todo -> cascade completion -> unschedule_todo -> undo/redo
        let todo = TodoItem {
            id: "todo-u1".to_string(),
            title: "Ship M1".to_string(),
            notes: "Rust FFI".to_string(),
            due_date: None,
            priority: 2,
            color: CalendarColor::Amber,
            completed: false,
            scheduled_event_id: None,
            created_at_ms: 1_700_000_000_000,
        };
        call_json("upsert_todo", serde_json::json!({ "todo": todo }));

        let sched = call_json(
            "schedule_todo",
            serde_json::json!({
                "todo_id": "todo-u1",
                "date": "2027-04-02",
                "start_min": 840,
                "end_min": 900
            }),
        );
        assert_eq!(sched["ok"], true);
        let sched_ev_id = sched["event"]["id"].as_str().unwrap().to_string();
        assert_eq!(sched["todo"]["scheduled_event_id"], sched_ev_id);
        assert_eq!(sched["todo"]["due_date"], "2027-04-02");

        // Completing the event cascades to the linked todo.
        let mut done_ev: CalendarEvent = serde_json::from_value(sched["event"].clone()).unwrap();
        done_ev.completed = true;
        let sync_res = call_json(
            "upsert_event",
            serde_json::json!({ "event": done_ev, "record_undo": false }),
        );
        assert_eq!(sync_res["synced_todo"]["completed"], true);

        // Unschedule todo -> removes event & clears link; undo restores both.
        let unsched = call_json("unschedule_todo", serde_json::json!({ "todo_id": "todo-u1" }));
        assert_eq!(unsched["removed_event_id"], sched_ev_id);
        assert!(unsched["todo"]["scheduled_event_id"].is_null());

        let u_unsched = call_json("undo", serde_json::json!({}));
        assert!(
            u_unsched["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == sched_ev_id)
        );
        assert!(
            u_unsched["todos"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["id"] == "todo-u1" && t["scheduled_event_id"] == sched_ev_id)
        );

        // 4. Convert event to todo -> undo restores event & deletes created todo.
        let ev2 = sample_event("ev-conv", "Convert Me", d, 960, 1020, CalendarColor::Teal);
        call_json(
            "upsert_event",
            serde_json::json!({ "event": ev2, "record_undo": false }),
        );
        let conv = call_json(
            "convert_event_to_todo",
            serde_json::json!({ "event_id": "ev-conv", "remove_event": true }),
        );
        assert_eq!(conv["ok"], true);
        assert_eq!(conv["removed_event_id"], "ev-conv");
        let conv_todo_id = conv["todo"]["id"].as_str().unwrap().to_string();

        let u_conv = call_json("undo", serde_json::json!({}));
        assert!(
            u_conv["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-conv")
        );
        assert!(
            !u_conv["todos"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["id"] == conv_todo_id)
        );
        let r_conv = call_json("redo", serde_json::json!({}));
        assert!(
            !r_conv["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-conv")
        );
        assert!(
            r_conv["todos"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["id"] == conv_todo_id)
        );
    }

    #[test]
    fn nlp_zh_ja_en_event_and_todo_commit() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("nlp");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        // 1. Zh fuzzy event with prep + followup
        let zh_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "周二上午 粗剪评审 1小时 提前30分钟准备 留30分钟收尾",
                "visible_days": ["2026-12-21", "2026-12-22", "2026-12-23"],
                "today": "2026-12-21",
                "now_mins": 480,
                "lang": "zh"
            }),
        );
        assert_eq!(zh_nl["ok"], true);
        assert_eq!(zh_nl["spec"]["title"], "粗剪评审");
        assert_eq!(zh_nl["spec"]["prep_mins"], 30);
        let first_cand = zh_nl["candidates"][0].clone();
        assert!(first_cand.is_object());

        let commit_zh = call_json(
            "commit_nl",
            serde_json::json!({
                "spec": zh_nl["spec"],
                "candidate": first_cand,
                "lang": "zh"
            }),
        );
        assert_eq!(commit_zh["ok"], true);
        let created = commit_zh["created_events"].as_array().unwrap();
        assert_eq!(created, commit_zh["created"].as_array().unwrap());
        assert_eq!(created[0]["title"], "粗剪评审");
        assert_eq!(created[0]["prep_mins"], 30);
        assert_eq!(created[0]["prep_kind"], "prep");
        // No duplicate standalone prep event created.
        assert!(!created.iter().any(|e| e["title"].as_str().unwrap().contains("准备")));

        // Explicit null override clears prep_mins.
        let cleared_prep = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "周二上午 粗剪评审 1小时 提前30分钟准备",
                "visible_days": ["2026-12-21", "2026-12-22"],
                "today": "2026-12-21",
                "now_mins": 480,
                "lang": "zh",
                "prep_mins": null
            }),
        );
        assert!(cleared_prep["spec"]["prep_mins"].is_null());

        // 2. Ja event with location using commit_nl_candidate alias
        let ja_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "明日午後3時にスターバックスで会議",
                "visible_days": ["2026-12-24", "2026-12-25"],
                "today": "2026-12-24",
                "now_mins": 570,
                "lang": "ja"
            }),
        );
        assert_eq!(ja_nl["spec"]["title"], "会議");
        let commit_ja = call_json(
            "commit_nl_candidate",
            serde_json::json!({
                "spec": ja_nl["spec"],
                "candidate": ja_nl["candidates"][0],
                "lang": "ja"
            }),
        );
        assert_eq!(commit_ja["ok"], true);
        assert_eq!(commit_ja["created_events"][0]["notes"], "場所：スターバックス");

        // 3. En event
        let en_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "Meeting at Starbucks tomorrow at 3pm for 2 hours",
                "visible_days": ["2026-12-24", "2026-12-25"],
                "today": "2026-12-24",
                "now_mins": 570,
                "lang": "zh"
            }),
        );
        assert_eq!(en_nl["spec"]["title"], "Meeting");
        assert_eq!(en_nl["spec"]["duration_mins"], 120);
        let commit_en = call_json(
            "commit_nl",
            serde_json::json!({
                "spec": en_nl["spec"],
                "candidate": en_nl["candidates"][0],
                "lang": "zh"
            }),
        );
        assert_eq!(commit_en["ok"], true);
        assert_eq!(commit_en["created_events"][0]["start_min"], 15 * 60);
        assert_eq!(commit_en["created_events"][0]["end_min"], 17 * 60);

        // 4. All-day event committed directly without candidate
        let allday_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "12月25日派对",
                "visible_days": ["2026-12-24", "2026-12-25"],
                "today": "2026-12-24",
                "now_mins": 570,
                "lang": "zh"
            }),
        );
        assert_eq!(allday_nl["spec"]["all_day"], true);
        let commit_ad = call_json(
            "commit_nl",
            serde_json::json!({ "spec": allday_nl["spec"], "lang": "zh" }),
        );
        assert_eq!(commit_ad["ok"], true);
        assert_eq!(commit_ad["created_events"][0]["all_day"], true);

        // 5. Todo without schedule + Todo with schedule
        let todo_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "待办 明天前提交报告 紧急 备注：同步更新版本号",
                "visible_days": ["2026-12-24", "2026-12-25"],
                "today": "2026-12-24",
                "now_mins": 570,
                "lang": "zh"
            }),
        );
        assert_eq!(todo_nl["spec"]["target"], "todo");
        let commit_todo = call_json(
            "commit_nl",
            serde_json::json!({ "spec": todo_nl["spec"], "lang": "zh" }),
        );
        assert_eq!(commit_todo["ok"], true);
        assert_eq!(commit_todo["created_events"].as_array().unwrap().len(), 0);
        assert_eq!(commit_todo["created_todo"]["title"], "提交报告");
        assert_eq!(commit_todo["created_todo"]["priority"], 2);
        assert_eq!(commit_todo["created_todo"]["notes"], "同步更新版本号");

        let sched_todo_nl = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "任务 明天下午3点代码评审 #工作",
                "visible_days": ["2026-12-24", "2026-12-25"],
                "today": "2026-12-24",
                "now_mins": 570,
                "lang": "zh"
            }),
        );
        let commit_st = call_json(
            "commit_nl",
            serde_json::json!({
                "spec": sched_todo_nl["spec"],
                "candidate": sched_todo_nl["candidates"][0],
                "lang": "zh"
            }),
        );
        assert_eq!(commit_st["ok"], true);
        assert_eq!(commit_st["created_events"].as_array().unwrap().len(), 1);
        assert_eq!(
            commit_st["created_todo"]["scheduled_event_id"],
            commit_st["created_events"][0]["id"]
        );
    }

    #[test]
    fn backup_export_inspect_tamper_merge_replace_and_gfs_prune() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("backup");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let fp0 = call_json("backup_fingerprint", serde_json::json!({}));
        assert_eq!(fp0["ok"], true);
        let fp0_str = fp0["fingerprint"].as_str().unwrap();
        assert_eq!(fp0_str.len(), 16);

        // Save/load backup config
        let cfg = BackupConfig {
            device_name: "Pixel-9-Pro".to_string(),
            server_url: "https://backup.example.com".to_string(),
            ..Default::default()
        };
        assert_eq!(
            call_json("save_backup_config", serde_json::json!({ "config": cfg }))["ok"],
            true
        );
        let loaded_cfg = call_json("load_backup_config", serde_json::json!({}));
        assert_eq!(loaded_cfg["config"]["device_name"], "Pixel-9-Pro");

        let d = NaiveDate::from_ymd_opt(2027, 5, 1).unwrap();
        let bk_ev = sample_event("ev-bk-1", "Backup Marker", d, 600, 660, CalendarColor::Coral);
        call_json("upsert_event", serde_json::json!({ "event": bk_ev }));

        let fp1 = call_json("backup_fingerprint", serde_json::json!({}));
        assert_ne!(fp0_str, fp1["fingerprint"].as_str().unwrap());

        let exported = call_json(
            "backup_export",
            serde_json::json!({ "device_name": "Pixel-9-Pro" }),
        );
        assert_eq!(exported["ok"], true);
        let raw_json = exported["json"].as_str().unwrap().to_string();

        let inspected = call_json("backup_inspect", serde_json::json!({ "raw": raw_json }));
        assert_eq!(inspected["ok"], true);
        assert_eq!(inspected["schema_version"], 1);
        assert_eq!(inspected["device_name"], "Pixel-9-Pro");
        assert_eq!(inspected["checksum"], exported["checksum"]);

        // 1-byte tamper must be rejected by both inspect and restore.
        let tampered = raw_json.replacen("Backup Marker", "Backup Narker", 1);
        assert_eq!(
            call_json("backup_inspect", serde_json::json!({ "raw": tampered }))["ok"],
            false
        );
        assert_eq!(
            call_json(
                "backup_restore",
                serde_json::json!({ "raw": tampered, "mode": "replace" })
            )["ok"],
            false
        );

        // Add local-only event, then merge restore with safety backup.
        let local_ev = sample_event("ev-local-only", "Local Only", d, 720, 780, CalendarColor::Mint);
        call_json("upsert_event", serde_json::json!({ "event": local_ev }));
        let safety_dir = dir.0.join("safety");

        let merged = call_json(
            "backup_restore",
            serde_json::json!({
                "raw": raw_json,
                "mode": "merge",
                "safety_backup_dir": safety_dir.to_string_lossy(),
                "device_name": "Pixel-9-Pro"
            }),
        );
        assert_eq!(merged["ok"], true);
        let safety_path = merged["safety_path"].as_str().unwrap();
        let safety_raw = std::fs::read_to_string(safety_path).expect("safety file written");
        assert_eq!(
            call_json("backup_inspect", serde_json::json!({ "raw": safety_raw }))["ok"],
            true
        );
        assert!(
            merged["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-bk-1")
        );
        assert!(
            merged["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-local-only")
        );

        // Replace restore drops local-only event and resets undo history.
        let replaced = call_json(
            "backup_restore",
            serde_json::json!({ "raw": raw_json, "mode": "replace" }),
        );
        assert_eq!(replaced["ok"], true);
        assert_eq!(replaced["can_undo"], false);
        assert!(
            replaced["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-bk-1")
        );
        assert!(
            !replaced["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == "ev-local-only")
        );

        // GFS prune pure call
        let now = Utc::now();
        let mut slots = Vec::new();
        for i in 0..12 {
            slots.push(serde_json::json!({
                "id": format!("h-{i}"),
                "created_at_utc": (now - Duration::minutes(i * 45)).to_rfc3339(),
                "is_safety": false
            }));
        }
        slots.push(serde_json::json!({
            "id": "ancient",
            "created_at_utc": (now - Duration::weeks(20)).to_rfc3339(),
            "is_safety": false
        }));
        slots.push(serde_json::json!({
            "id": "safety-1",
            "created_at_utc": (now - Duration::weeks(15)).to_rfc3339(),
            "is_safety": true
        }));
        let gfs = call_json(
            "backup_gfs_prune",
            serde_json::json!({ "slots": slots, "now_utc": now.to_rfc3339() }),
        );
        assert_eq!(gfs["ok"], true);
        let pruned: Vec<&str> = gfs["pruned_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(pruned.contains(&"ancient"));
        assert!(!pruned.contains(&"safety-1"));
        assert!(!pruned.contains(&"h-0"));
    }

    #[test]
    fn weather_updater_ics_and_google_config() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("parsers");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        // 1. Weather cities & forecast
        let city_raw = r#"[
            {"name":"北京市","affiliation":"中国","locationKey":"weathercn:101010100","latitude":"39.904","longitude":"116.408"},
            {"name":"东京","affiliation":"日本","locationKey":"accu:226396","latitude":"35.683","longitude":"139.809"}
        ]"#;
        let cities = call_json("weather_parse_cities", serde_json::json!({ "raw": city_raw }));
        assert_eq!(cities["ok"], true);
        assert_eq!(cities["cities"].as_array().unwrap().len(), 2);

        let forecast_raw = r#"{
            "current": { "weather": "0" },
            "forecastDaily": {
                "pubTime": "2026-12-24T09:00:00+08:00",
                "temperature": { "value": [
                    {"from":"12","to":"3"},{"from":"10","to":"2"},{"from":"8","to":"1"},
                    {"from":"7","to":"0"},{"from":"9","to":"1"},{"from":"11","to":"3"},
                    {"from":"13","to":"4"}
                ]},
                "weather": { "value": [
                    {"from":"1","to":"0"},{"from":"2","to":"1"},{"from":"7","to":"2"},
                    {"from":"14","to":"2"},{"from":"4","to":"1"},{"from":"18","to":"1"},
                    {"from":"20","to":"0"}
                ]}
            }
        }"#;
        let forecast = call_json(
            "weather_parse_forecast",
            serde_json::json!({ "raw": forecast_raw, "today": "2026-12-24" }),
        );
        assert_eq!(forecast["ok"], true);
        assert_eq!(forecast["days"].as_array().unwrap().len(), 7);
        assert_eq!(forecast["days"][0]["kind"], "sunny");
        assert_eq!(forecast["days"][0]["temp_high"], 12);

        // 2. Updater parse release for Android APK + bundled notes
        let gh_raw = r###"{
            "tag_name": "v1.2.0",
            "name": "Day0 v1.2.0",
            "body": "## Mobile\n- Android APK support\n",
            "html_url": "https://github.com/hoangmaituan882-hue/Day0/releases/tag/v1.2.0",
            "published_at": "2026-12-30T10:00:00Z",
            "draft": false,
            "assets": [
                {
                    "name": "day0-windows-x86_64.zip",
                    "browser_download_url": "https://github.com/hoangmaituan882-hue/Day0/releases/download/v1.2.0/day0-windows-x86_64.zip",
                    "size": 10000000
                },
                {
                    "name": "day0-android-arm64-v8a.apk",
                    "browser_download_url": "https://github.com/hoangmaituan882-hue/Day0/releases/download/v1.2.0/day0-android-arm64-v8a.apk",
                    "size": 18000000,
                    "digest": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            ]
        }"###;
        let upd = call_json(
            "updater_parse_release",
            serde_json::json!({
                "raw": gh_raw,
                "current_version": "1.0.0",
                "platform": "android"
            }),
        );
        assert_eq!(upd["ok"], true);
        assert_eq!(upd["has_update"], true);
        assert_eq!(upd["is_trusted_url"], true);
        assert_eq!(upd["release"]["asset_name"], "day0-android-arm64-v8a.apk");
        assert_eq!(upd["note_blocks"].as_array().unwrap().len(), 2);

        let notes = call_json("updater_bundled_notes", serde_json::json!({ "lang": "ja" }));
        assert_eq!(notes["ok"], true);
        assert!(!notes["blocks"].as_array().unwrap().is_empty());

        // 3. ICS parse/apply + replace + truncation guard + export
        let ics_v1 = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:ics-1\r\n\
SUMMARY:Feed Event A\r\n\
DTSTART:20270601T100000\r\n\
DTEND:20270601T110000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:ics-2\r\n\
SUMMARY:Feed Event B\r\n\
DTSTART:20270602T140000\r\n\
DTEND:20270602T150000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let r_ics1 = call_json(
            "ics_parse_and_apply",
            serde_json::json!({ "raw": ics_v1, "feed_id": "holidays", "color": "teal" }),
        );
        assert_eq!(r_ics1["ok"], true);
        assert_eq!(r_ics1["upserted"], 2);
        assert_eq!(r_ics1["deleted"], 0);

        // Truncated ICS is rejected without deleting existing events.
        let r_trunc = call_json(
            "ics_parse_and_apply",
            serde_json::json!({ "raw": "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n", "feed_id": "holidays", "color": "teal" }),
        );
        assert_eq!(r_trunc["ok"], false);

        // Updated feed removes ics-2 and keeps ics-1.
        let ics_v2 = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:ics-1\r\n\
SUMMARY:Feed Event A Updated\r\n\
DTSTART:20270601T100000\r\n\
DTEND:20270601T113000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
        let r_ics2 = call_json(
            "ics_parse_and_apply",
            serde_json::json!({ "raw": ics_v2, "feed_id": "holidays", "color": "teal" }),
        );
        assert_eq!(r_ics2["ok"], true);
        assert_eq!(r_ics2["upserted"], 1);
        assert_eq!(r_ics2["deleted"], 1);

        let exported_ics = call_json("ics_export", serde_json::json!({}));
        assert_eq!(exported_ics["ok"], true);
        let ics_text = exported_ics["ics"].as_str().unwrap();
        assert!(ics_text.contains("BEGIN:VCALENDAR"));
        assert!(ics_text.contains("SUMMARY:Feed Event A Updated"));
        assert!(!ics_text.contains("Feed Event B"));

        // 4. Google config roundtrip
        let gcfg = GoogleCalendarConfig {
            calendar_id: "work@example.com".to_string(),
            ..Default::default()
        };
        assert_eq!(
            call_json("save_google_config", serde_json::json!({ "config": gcfg }))["ok"],
            true
        );
        let loaded_g = call_json("load_google_config", serde_json::json!({}));
        assert_eq!(loaded_g["ok"], true);
        assert_eq!(loaded_g["config"]["calendar_id"], "work@example.com");
    }

    fn sample_screen_time_backup_json() -> String {
        use day0_core::screen_time_sync::{
            ScreenTimeSyncSnapshot, SyncAppEntry, SyncBlock, SyncBlockApp, SyncCategoryEntry,
            SyncDayDetail, SyncDaySummary, SyncMoment, SyncThreadEntry,
        };

        let d1 = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let ev = sample_event(
            "ev-desktop-1",
            "Desktop Event",
            d2,
            9 * 60,
            10 * 60,
            CalendarColor::Sky,
        );
        let st = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-24T20:00:00+08:00".into(),
            source_device: "Desktop-Win".into(),
            categories: vec![
                SyncCategoryEntry {
                    id: "development".into(),
                    name: "开发编程".into(),
                    color: 0x4C7DF0,
                },
                SyncCategoryEntry {
                    id: "video".into(),
                    name: "影音视频".into(),
                    color: 0xEA8C38,
                },
                SyncCategoryEntry {
                    id: "communication".into(),
                    name: "沟通协作".into(),
                    color: 0x6366F1,
                },
            ],
            apps: vec![
                SyncAppEntry {
                    exe: "code.exe".into(),
                    name: "VS Code".into(),
                    cat: 0,
                    browser: false,
                },
                SyncAppEntry {
                    exe: "chrome.exe".into(),
                    name: "Chrome".into(),
                    cat: 1,
                    browser: true,
                },
                SyncAppEntry {
                    exe: "wechat.exe".into(),
                    name: "WeChat".into(),
                    cat: 2,
                    browser: false,
                },
            ],
            threads: vec![
                SyncThreadEntry {
                    key: "repo:day0".into(),
                    name: "day0".into(),
                    cat: 0,
                    color_idx: 0,
                    domain: None,
                },
                SyncThreadEntry {
                    key: "site:bilibili.com".into(),
                    name: "哔哩哔哩".into(),
                    cat: 1,
                    color_idx: 1,
                    domain: Some("bilibili.com".into()),
                },
                SyncThreadEntry {
                    key: "app:wechat.exe".into(),
                    name: "WeChat".into(),
                    cat: 2,
                    color_idx: 3,
                    domain: None,
                },
            ],
            summaries: vec![
                SyncDaySummary {
                    d: d1,
                    sec: 1200,
                    cats: vec![(0, 1200)],
                },
                SyncDaySummary {
                    d: d2,
                    sec: 2100,
                    cats: vec![(0, 1500), (1, 400), (2, 200)],
                },
            ],
            days: vec![SyncDayDetail {
                d: d2,
                sec: 2100,
                first_m: Some(600),
                last_m: Some(720),
                cats: vec![(0, 1500), (1, 400), (2, 200)],
                gaps: vec![(6250, 6650, 2400)],
                blocks: vec![
                    SyncBlock {
                        s: 600,
                        e: 615,
                        cat: 0,
                        sec: 700,
                        cats: vec![(0, 700)],
                        apps: vec![SyncBlockApp {
                            app: 0,
                            sec: 700,
                            doms: vec![],
                            title: Some("sync.rs".into()),
                        }],
                        title: Some("sync.rs".into()),
                    },
                    SyncBlock {
                        s: 615,
                        e: 630,
                        cat: 1,
                        sec: 400,
                        cats: vec![(1, 400)],
                        apps: vec![SyncBlockApp {
                            app: 1,
                            sec: 400,
                            doms: vec![("bilibili.com".into(), 400)],
                            title: None,
                        }],
                        title: None,
                    },
                    SyncBlock {
                        s: 630,
                        e: 645,
                        cat: 0,
                        sec: 800,
                        cats: vec![(0, 800)],
                        apps: vec![SyncBlockApp {
                            app: 0,
                            sec: 800,
                            doms: vec![],
                            title: Some("storage.rs".into()),
                        }],
                        title: Some("storage.rs".into()),
                    },
                ],
                moments: vec![
                    SyncMoment {
                        th: 0,
                        app: 0,
                        s: 6000,
                        e: 6050,
                        sec: 300,
                        n: 1,
                        t: Some("a.rs".into()),
                    },
                    SyncMoment {
                        th: 0,
                        app: 0,
                        s: 6080,
                        e: 6150,
                        sec: 420,
                        n: 2,
                        t: Some("sync.rs".into()),
                    },
                    SyncMoment {
                        th: 1,
                        app: 1,
                        s: 6150,
                        e: 6200,
                        sec: 400,
                        n: 1,
                        t: None,
                    },
                    SyncMoment {
                        th: 2,
                        app: 2,
                        s: 6200,
                        e: 6230,
                        sec: 200,
                        n: 1,
                        t: None,
                    },
                    SyncMoment {
                        th: 0,
                        app: 0,
                        s: 6700,
                        e: 6800,
                        sec: 600,
                        n: 1,
                        t: Some("after-away.rs".into()),
                    },
                ],
            }],
        };

        let env = build_backup_envelope_with_screen_time(
            &[ev],
            &[],
            &AppPrefs::default(),
            "Desktop-Win",
            Some(st),
        )
        .unwrap();
        serialize_backup_envelope(&env).unwrap()
    }

    #[test]
    fn screen_time_ffi_lazy_queries_rebucket_export_preserve_cache_clear_and_guards() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("st_ffi");

        let init = init_temp_db(&dir);
        assert_eq!(init["ok"], true);
        assert_eq!(init["screen_time_rev"], 1);

        let snap0 = call_json("snapshot", serde_json::json!({}));
        assert_eq!(snap0["screen_time_rev"], 1);

        // Before restore: st_meta has_data=false, range/summaries return empty arrays
        let meta_empty = call_json("st_meta", serde_json::json!({}));
        assert_eq!(meta_empty["ok"], true);
        assert_eq!(meta_empty["has_data"], false);
        assert_eq!(meta_empty["total_days"], 0);
        assert_eq!(meta_empty["screen_time_rev"], 1);
        assert_eq!(
            call_json(
                "st_range_days",
                serde_json::json!({ "start_date": "2026-12-20", "end_date": "2026-12-25" })
            )["days"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            call_json(
                "st_summaries",
                serde_json::json!({ "start_date": "2026-12-01", "end_date": "2026-12-31" })
            )["days"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        // Inspect backup containing Screen Time
        let raw_with_st = sample_screen_time_backup_json();
        let insp = call_json("backup_inspect", serde_json::json!({ "raw": raw_with_st }));
        assert_eq!(insp["ok"], true);
        assert_eq!(insp["has_screen_time"], true);
        assert_eq!(insp["screen_time_days"], 2);
        let orig_st_cs = insp["screen_time_checksum"]
            .as_str()
            .expect("screen_time_checksum")
            .to_string();
        assert_eq!(orig_st_cs.len(), 64);

        // Restore backup with Screen Time -> bumps screen_time_rev to 2 and reports has_screen_time=true
        let restored = call_json(
            "backup_restore",
            serde_json::json!({ "raw": raw_with_st, "mode": "replace" }),
        );
        assert_eq!(restored["ok"], true);
        assert_eq!(restored["screen_time_rev"], 2);
        assert_eq!(restored["has_screen_time"], true);

        // st_meta in JA localizes category names
        let meta_ja = call_json("st_meta", serde_json::json!({ "lang": "ja" }));
        assert_eq!(meta_ja["ok"], true);
        assert_eq!(meta_ja["has_data"], true);
        assert_eq!(meta_ja["source_device"], "Desktop-Win");
        assert_eq!(meta_ja["checksum"], orig_st_cs);
        assert_eq!(meta_ja["total_days"], 2);
        assert_eq!(meta_ja["detail_days"], 1);
        assert_eq!(meta_ja["earliest_date"], "2026-12-20");
        assert_eq!(meta_ja["latest_date"], "2026-12-24");
        assert_eq!(meta_ja["latest_detail_date"], "2026-12-24");
        assert_eq!(meta_ja["screen_time_rev"], 2);
        assert_eq!(meta_ja["categories"][0]["name"], "開発");
        assert_eq!(meta_ja["categories"][1]["name"], "動画");

        // st_range_days: 15m vs 30m vs 60m + lanes + JA localization
        let r15 = call_json(
            "st_range_days",
            serde_json::json!({
                "start_date": "2026-12-20",
                "end_date": "2026-12-25",
                "bucket_mins": 15,
                "merge_gap_mins": 5,
                "max_lanes": 2,
                "lang": "ja"
            }),
        );
        assert_eq!(r15["ok"], true);
        assert_eq!(r15["screen_time_rev"], 2);
        let d15_arr = r15["days"].as_array().unwrap();
        assert_eq!(d15_arr.len(), 2); // 12-20 (summary-only) and 12-24 (detail)
        assert_eq!(d15_arr[0]["date"], "2026-12-20");
        assert_eq!(d15_arr[0]["has_detail"], false);
        let day24_15 = &d15_arr[1];
        assert_eq!(day24_15["date"], "2026-12-24");
        assert_eq!(day24_15["has_detail"], true);
        assert_eq!(day24_15["blocks"].as_array().unwrap().len(), 3);
        assert_eq!(day24_15["blocks"][0]["dominant_cat_name"], "開発");
        assert_eq!(day24_15["blocks"][1]["dominant_cat_name"], "動画");
        assert_eq!(day24_15["lanes"].as_array().unwrap().len(), 2);
        assert_eq!(day24_15["lanes"][0].as_array().unwrap().len(), 2);
        assert_eq!(day24_15["lanes"][0][0]["session_count"], 3);
        assert_eq!(day24_15["lanes"][1][0]["is_rest"], true);

        // Verify st_day_cache cached all 6 dates in [12-20..=12-25] including empty days
        {
            let guard = ENGINE.lock().unwrap();
            let eng = guard.as_ref().unwrap();
            assert!(eng.st_meta_cache.is_some());
            assert_eq!(eng.st_day_cache.len(), 6);
        }

        // 30m rebucket merges into 1 block 10:00..11:00; max_lanes=6 yields 3 lanes with no rest lane
        let r30 = call_json(
            "st_range_days",
            serde_json::json!({
                "start_date": "2026-12-24",
                "end_date": "2026-12-24",
                "bucket_mins": 30,
                "merge_gap_mins": 5,
                "max_lanes": 6,
                "lang": "zh"
            }),
        );
        let b30 = r30["days"][0]["blocks"].as_array().unwrap();
        assert_eq!(b30.len(), 1);
        assert_eq!(b30[0]["start_min"], 600);
        assert_eq!(b30[0]["end_min"], 660);
        assert_eq!(b30[0]["dominant_cat_name"], "开发编程");
        assert_eq!(r30["days"][0]["lanes"].as_array().unwrap().len(), 3);

        // 60m rebucket also merges cleanly into 1 block 10:00..11:00
        let r60 = call_json(
            "st_range_days",
            serde_json::json!({
                "start_date": "2026-12-24",
                "end_date": "2026-12-24",
                "bucket_mins": 60,
                "lang": "zh"
            }),
        );
        assert_eq!(r60["days"][0]["blocks"].as_array().unwrap().len(), 1);
        assert_eq!(r60["days"][0]["blocks"][0]["active_ms"], 1_900_000);

        // st_summaries returns localized day summaries across wider range
        let sums = call_json(
            "st_summaries",
            serde_json::json!({
                "start_date": "2026-01-01",
                "end_date": "2026-12-31",
                "lang": "ja"
            }),
        );
        assert_eq!(sums["ok"], true);
        assert_eq!(sums["screen_time_rev"], 2);
        let sum_days = sums["days"].as_array().unwrap();
        assert_eq!(sum_days.len(), 2);
        assert_eq!(sum_days[1]["date"], "2026-12-24");
        assert_eq!(sum_days[1]["total_active_ms"], 2_100_000);
        assert_eq!(sum_days[1]["dominant_color"], 0x4C7DF0);
        assert_eq!(sum_days[1]["categories"][0]["name"], "開発");

        // Mobile edits an event and calls backup_export (default include_screen_time: true)
        // -> synced Desktop Screen Time MUST be re-attached!
        let mob_ev = sample_event(
            "ev-mobile-edit",
            "Mobile Edited",
            NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            14 * 60,
            15 * 60,
            CalendarColor::Mint,
        );
        call_json("upsert_event", serde_json::json!({ "event": mob_ev }));

        let exp_default = call_json("backup_export", serde_json::json!({ "device_name": "Phone" }));
        assert_eq!(exp_default["ok"], true);
        assert_eq!(exp_default["has_screen_time"], true);
        assert_eq!(exp_default["screen_time_checksum"], orig_st_cs);
        let exp_insp = call_json(
            "backup_inspect",
            serde_json::json!({ "raw": exp_default["json"] }),
        );
        assert_eq!(exp_insp["ok"], true);
        assert_eq!(exp_insp["has_screen_time"], true);
        assert_eq!(exp_insp["screen_time_days"], 2);

        // backup_export with include_screen_time: false omits screen time cleanly
        let exp_plain = call_json(
            "backup_export",
            serde_json::json!({ "device_name": "Phone", "include_screen_time": false }),
        );
        assert_eq!(exp_plain["ok"], true);
        assert_eq!(exp_plain["has_screen_time"], false);
        assert!(exp_plain.get("screen_time_checksum").is_none());
        let plain_raw = exp_plain["json"].as_str().unwrap().to_string();

        // backup_restore (Replace) with pure calendar backup (screen_time: None) preserves synced Screen Time!
        let safety_dir = dir.0.join("st_safety");
        let rep_plain = call_json(
            "backup_restore",
            serde_json::json!({
                "raw": plain_raw,
                "mode": "replace",
                "safety_backup_dir": safety_dir.to_string_lossy(),
                "device_name": "Phone"
            }),
        );
        assert_eq!(rep_plain["ok"], true);
        assert_eq!(rep_plain["has_screen_time"], true);
        assert_eq!(rep_plain["screen_time_rev"], 2); // unchanged since incoming had no screen_time
        // Safety snapshot omits screen_time to stay fast & tiny
        let safety_raw = std::fs::read_to_string(rep_plain["safety_path"].as_str().unwrap()).unwrap();
        let safety_insp = call_json("backup_inspect", serde_json::json!({ "raw": safety_raw }));
        assert_eq!(safety_insp["ok"], true);
        assert_eq!(safety_insp["has_screen_time"], false);

        // Existing screen time is still queryable after pure calendar replace
        let meta_after_plain = call_json("st_meta", serde_json::json!({}));
        assert_eq!(meta_after_plain["has_data"], true);
        assert_eq!(meta_after_plain["total_days"], 2);

        // shrink_memory clears st_meta_cache & st_day_cache
        assert_eq!(call_json("shrink_memory", serde_json::json!({}))["ok"], true);
        {
            let guard = ENGINE.lock().unwrap();
            let eng = guard.as_ref().unwrap();
            assert!(eng.st_meta_cache.is_none());
            assert!(eng.st_day_cache.is_empty());
        }

        // Cache cap check: querying two ranges totaling > 36 days keeps st_day_cache <= 36
        assert_eq!(
            call_json(
                "st_range_days",
                serde_json::json!({ "start_date": "2026-11-01", "end_date": "2026-11-30" })
            )["ok"],
            true
        );
        assert_eq!(
            call_json(
                "st_range_days",
                serde_json::json!({ "start_date": "2026-12-01", "end_date": "2026-12-30" })
            )["ok"],
            true
        );
        {
            let guard = ENGINE.lock().unwrap();
            let eng = guard.as_ref().unwrap();
            assert_eq!(eng.st_day_cache.len(), MAX_ST_DAY_CACHE);
        }

        // st_clear wipes SQLite + caches and bumps screen_time_rev
        let cleared = call_json("st_clear", serde_json::json!({}));
        assert_eq!(cleared["ok"], true);
        assert_eq!(cleared["screen_time_rev"], 3);
        {
            let guard = ENGINE.lock().unwrap();
            let eng = guard.as_ref().unwrap();
            assert!(eng.st_meta_cache.is_none());
            assert!(eng.st_day_cache.is_empty());
        }
        let meta_cleared = call_json("st_meta", serde_json::json!({}));
        assert_eq!(meta_cleared["has_data"], false);
        assert_eq!(meta_cleared["screen_time_rev"], 3);

        // Guard tests: invalid date ranges rejected cleanly
        assert_eq!(
            call_json(
                "st_range_days",
                serde_json::json!({ "start_date": "2026-12-25", "end_date": "2026-12-24" })
            )["ok"],
            false
        );
        assert_eq!(
            call_json(
                "st_range_days",
                serde_json::json!({ "start_date": "2026-11-01", "end_date": "2026-12-03" })
            )["ok"],
            false
        );
        assert_eq!(
            call_json(
                "st_summaries",
                serde_json::json!({ "start_date": "2026-12-25", "end_date": "2026-12-24" })
            )["ok"],
            false
        );
        assert_eq!(
            call_json(
                "st_summaries",
                serde_json::json!({ "start_date": "2025-01-01", "end_date": "2026-02-06" })
            )["ok"],
            false
        );
    }

    #[test]
    fn backup_sync_base_diff_and_resolve_conflict_with_safety_and_screen_time() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("sync_diff_ffi");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        // Seed a clean baseline containing Screen Time from Desktop
        let raw_with_st = sample_screen_time_backup_json();
        let restored = call_json(
            "backup_restore",
            serde_json::json!({ "raw": raw_with_st, "mode": "replace" }),
        );
        assert_eq!(restored["ok"], true);
        assert_eq!(restored["has_screen_time"], true);
        let orig_st_cs = call_json("st_meta", serde_json::json!({}))["checksum"]
            .as_str()
            .unwrap()
            .to_string();

        // Save baseline at rev 5 and record last_remote_rev=5 in BackupConfig
        let save_base = call_json("backup_save_sync_base", serde_json::json!({ "rev": 5 }));
        assert_eq!(save_base["ok"], true);
        assert_eq!(save_base["data"]["saved_rev"], 5);

        let cfg = BackupConfig {
            device_name: "Phone-Local".to_string(),
            last_remote_rev: 5,
            last_local_edit_ts: 1_900_000_000,
            ..Default::default()
        };
        assert_eq!(
            call_json("save_backup_config", serde_json::json!({ "config": cfg }))["ok"],
            true
        );

        let d2 = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();

        // 1. Clean 3-way diff: local adds 11:00-12:00, remote adds 16:00-17:00 -> can_auto_merge == true
        let local_safe = sample_event("ev-l-am", "Local Coffee", d2, 11 * 60, 12 * 60, CalendarColor::Mint);
        assert_eq!(
            call_json("upsert_event", serde_json::json!({ "event": local_safe }))["ok"],
            true
        );

        let base_ev = sample_event("ev-desktop-1", "Desktop Event", d2, 9 * 60, 10 * 60, CalendarColor::Sky);
        let remote_safe = sample_event("ev-r-pm", "Remote Dinner", d2, 16 * 60, 17 * 60, CalendarColor::Amber);
        let remote_clean_env = build_backup_envelope_with_screen_time(
            &[base_ev.clone(), remote_safe.clone()],
            &[],
            &AppPrefs::default(),
            "Desktop-Win",
            None,
        )
        .unwrap();
        let remote_clean_raw = serialize_backup_envelope(&remote_clean_env).unwrap();

        let clean_diff = call_json(
            "backup_diff",
            serde_json::json!({
                "remote_raw": remote_clean_raw,
                "remote_rev": 6
            }),
        );
        assert_eq!(clean_diff["ok"], true);
        assert_eq!(clean_diff["data"]["has_base"], true);
        assert_eq!(clean_diff["data"]["can_auto_merge"], true);
        assert_eq!(clean_diff["data"]["summary"]["conflicts_count"], 0);
        assert_eq!(clean_diff["data"]["summary"]["local_added"], 1);
        assert_eq!(clean_diff["data"]["summary"]["remote_added"], 1);

        // 2. Exact-same-time collision + BothModified:
        // Local adds ev-l-14 at 14:00-15:00 and modifies ev-desktop-1 title;
        // Remote adds ev-r-14 at 14:00-15:00 (different title) and modifies ev-desktop-1 title.
        let mut local_mod = base_ev.clone();
        local_mod.title = "Desktop Event (Phone)".to_string();
        assert_eq!(
            call_json("upsert_event", serde_json::json!({ "event": local_mod }))["ok"],
            true
        );
        let local_col = sample_event("ev-l-14", "Gym", d2, 14 * 60, 15 * 60, CalendarColor::Mint);
        assert_eq!(
            call_json("upsert_event", serde_json::json!({ "event": local_col }))["ok"],
            true
        );

        let mut remote_mod = base_ev;
        remote_mod.title = "Desktop Event (PC)".to_string();
        let remote_col = sample_event("ev-r-14", "Client Call", d2, 14 * 60, 15 * 60, CalendarColor::Coral);
        let remote_conflict_env = build_backup_envelope_with_screen_time(
            &[remote_mod, remote_safe, remote_col],
            &[],
            &AppPrefs::default(),
            "Desktop-Win",
            None,
        )
        .unwrap();
        let remote_conflict_raw = serialize_backup_envelope(&remote_conflict_env).unwrap();

        let conflict_diff = call_json(
            "backup_diff",
            serde_json::json!({
                "remote_raw": remote_conflict_raw,
                "remote_rev": 6
            }),
        );
        assert_eq!(conflict_diff["ok"], true);
        assert_eq!(conflict_diff["data"]["has_base"], true);
        assert_eq!(conflict_diff["data"]["can_auto_merge"], false);
        let ev_conflicts = conflict_diff["data"]["event_conflicts"].as_array().unwrap();
        assert_eq!(ev_conflicts.len(), 2);
        assert_eq!(ev_conflicts[0]["conflict_id"], "ev:mod:ev-desktop-1");
        assert_eq!(ev_conflicts[0]["kind"], "both_modified");
        assert_eq!(ev_conflicts[1]["conflict_id"], "ev:time:ev-l-14|ev-r-14");
        assert_eq!(ev_conflicts[1]["kind"], "exact_time_collision");
        assert_eq!(ev_conflicts[1]["default_choice"], "keep_both");

        // 3. Resolve conflict with explicit choices + safety_backup_dir;
        // incoming remote has screen_time=None, so local Screen Time MUST be preserved in DB & export_json!
        let safety_dir = dir.0.join("resolve_safety");
        let resolved = call_json(
            "backup_resolve_conflict",
            serde_json::json!({
                "remote_raw": remote_conflict_raw,
                "remote_rev": 6,
                "resolution": {
                    "choices": {
                        "ev:mod:ev-desktop-1": "keep_remote",
                        "ev:time:ev-l-14|ev-r-14": "keep_local"
                    }
                },
                "safety_backup_dir": safety_dir.to_string_lossy(),
                "device_name": "Phone-Local"
            }),
        );
        assert_eq!(resolved["ok"], true);
        let data = &resolved["data"];
        assert_eq!(data["can_undo"], false);
        assert_eq!(data["has_screen_time"], true);
        assert_eq!(data["screen_time_checksum"], orig_st_cs);

        // Safety snapshot exists and verifies cleanly
        let safety_path = data["safety_path"].as_str().expect("safety_path written");
        let safety_raw = std::fs::read_to_string(safety_path).expect("read safety file");
        assert_eq!(
            call_json("backup_inspect", serde_json::json!({ "raw": safety_raw }))["ok"],
            true
        );

        // Fingerprint returned matches subsequent backup_fingerprint call 100%
        let fp_after = call_json("backup_fingerprint", serde_json::json!({}));
        assert_eq!(data["fingerprint"], fp_after["fingerprint"]);

        // Resolved events reflect keep_remote on ev-desktop-1, keep_local on collision, and both safe adds
        let evs = data["events"].as_array().unwrap();
        assert_eq!(evs.len(), 4);
        assert!(evs
            .iter()
            .any(|e| e["id"] == "ev-desktop-1" && e["title"] == "Desktop Event (PC)"));
        assert!(evs.iter().any(|e| e["id"] == "ev-l-am"));
        assert!(evs.iter().any(|e| e["id"] == "ev-r-pm"));
        assert!(evs.iter().any(|e| e["id"] == "ev-l-14"));
        assert!(!evs.iter().any(|e| e["id"] == "ev-r-14"));

        // export_json passes full SHA-256 verification and retains Desktop Screen Time
        let exp_insp = call_json(
            "backup_inspect",
            serde_json::json!({ "raw": data["export_json"] }),
        );
        assert_eq!(exp_insp["ok"], true);
        assert_eq!(exp_insp["has_screen_time"], true);
        assert_eq!(exp_insp["screen_time_checksum"], orig_st_cs);

        // Clearing sync base with rev == 0 switches subsequent backup_diff to 2-way fallback (has_base == false)
        let clear_base = call_json("backup_save_sync_base", serde_json::json!({ "rev": 0 }));
        assert_eq!(clear_base["ok"], true);
        assert_eq!(clear_base["data"]["saved_rev"], 0);

        let fallback_diff = call_json(
            "backup_diff",
            serde_json::json!({
                "remote_raw": remote_conflict_raw,
                "remote_rev": 6
            }),
        );
        assert_eq!(fallback_diff["ok"], true);
        assert_eq!(fallback_diff["data"]["has_base"], false);
    }

    #[test]
    fn backup_save_sync_base_with_raw_envelope_and_resolve_returns_remote_fingerprint() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("sync_base_raw_and_remote_fp");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let ev_base = sample_event("ev-base", "Base Event", d, 9 * 60, 10 * 60, CalendarColor::Sky);
        let ev_remote_only =
            sample_event("ev-r-only", "Remote Event", d, 13 * 60, 14 * 60, CalendarColor::Amber);
        let ev_live_local =
            sample_event("ev-live-edit", "Live Local Edit", d, 15 * 60, 16 * 60, CalendarColor::Mint);

        // Seed clean DB with ONLY ev_base (replace clears default demo seed events),
        // then apply live local edit (ev_live_local) after remote_raw is built.
        let seed_env = build_backup_envelope_with_screen_time(
            std::slice::from_ref(&ev_base),
            &[],
            &AppPrefs::default(),
            "Phone-A",
            None,
        )
        .unwrap();
        let seed_raw = serialize_backup_envelope(&seed_env).unwrap();
        assert_eq!(
            call_json(
                "backup_restore",
                serde_json::json!({ "raw": seed_raw, "mode": "replace" })
            )["ok"],
            true
        );
        assert_eq!(
            call_json("upsert_event", serde_json::json!({ "event": ev_live_local }))["ok"],
            true
        );

        let remote_env = build_backup_envelope_with_screen_time(
            &[ev_base.clone(), ev_remote_only.clone()],
            &[],
            &AppPrefs::default(),
            "Desktop-PC",
            None,
        )
        .unwrap();
        let remote_raw = serialize_backup_envelope(&remote_env).unwrap();
        let expected_remote_fp = format!(
            "{:016x}",
            compute_data_fingerprint(&remote_env.data.events, &remote_env.data.todos)
        );

        // Save sync base explicitly from remote_raw at rev 7 EVEN THOUGH live DB has ev-live-edit!
        let save_raw = call_json(
            "backup_save_sync_base",
            serde_json::json!({ "rev": 7, "raw": remote_raw }),
        );
        assert_eq!(save_raw["ok"], true);
        assert_eq!(save_raw["data"]["saved_rev"], 7);

        let cfg = BackupConfig {
            device_name: "Phone-A".to_string(),
            last_remote_rev: 7,
            ..Default::default()
        };
        assert_eq!(
            call_json("save_backup_config", serde_json::json!({ "config": cfg }))["ok"],
            true
        );

        // Diff against the SAME remote_raw: because base came from remote_raw (not live DB),
        // ev-live-edit is classified as local_added and ev-r-only as local_deleted (not remote_added)!
        let diff = call_json(
            "backup_diff",
            serde_json::json!({
                "remote_raw": remote_raw,
                "remote_rev": 8
            }),
        );
        assert_eq!(diff["ok"], true);
        assert_eq!(diff["data"]["has_base"], true);
        assert_eq!(diff["data"]["summary"]["local_added"], 1);
        assert_eq!(diff["data"]["summary"]["local_deleted"], 1);
        assert_eq!(diff["data"]["summary"]["remote_added"], 0);

        // Corrupt raw must fail cleanly
        let bad_raw = call_json(
            "backup_save_sync_base",
            serde_json::json!({ "rev": 8, "raw": "{not valid json" }),
        );
        assert_eq!(bad_raw["ok"], false);

        // backup_resolve_conflict returns remote_fingerprint matching remote_env data
        let resolved = call_json(
            "backup_resolve_conflict",
            serde_json::json!({
                "remote_raw": remote_raw,
                "remote_rev": 8,
                "resolution": { "global_override": "use_all_local" },
                "device_name": "Phone-A"
            }),
        );
        assert_eq!(resolved["ok"], true);
        assert_eq!(resolved["data"]["remote_fingerprint"], expected_remote_fp);
        assert_ne!(resolved["data"]["fingerprint"], expected_remote_fp);
    }

    #[test]
    fn out_of_range_year_rejected_without_poisoning_engine_mutex() {
        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("year_bounds");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        for bad_year in [i32::MIN, -1, 0, 10000, i32::MAX] {
            let m = call_json(
                "layout_month",
                serde_json::json!({ "year": bad_year, "month": 12 }),
            );
            assert_eq!(m["ok"], false);
            let y = call_json("year_index", serde_json::json!({ "year": bad_year }));
            assert_eq!(y["ok"], false);
        }

        // ENGINE mutex must remain healthy and serve valid requests immediately afterward
        let ok_month = call_json(
            "layout_month",
            serde_json::json!({ "year": 2026, "month": 12 }),
        );
        assert_eq!(ok_month["ok"], true);
        let ok_year = call_json("year_index", serde_json::json!({ "year": 2026 }));
        assert_eq!(ok_year["ok"], true);
        assert_eq!(ok_year["index"]["year"], 2026);
    }

    #[test]
    fn mutate_recurring_event_all_scopes_reset_and_undo_redo_and_nl_rule() {
        use day0_core::model::RecurrenceEnd;

        let _lock = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempTestDir::new("rec_mutate_ffi");
        assert_eq!(init_temp_db(&dir)["ok"], true);

        let d1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let d4 = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();

        // 1. Seed a clean daily series (Count=5) via upsert_event
        let mut master = sample_event("rec-m1", "Daily Standup", d1, 9 * 60, 9 * 60 + 30, CalendarColor::Mint);
        master.recurrence = Recurrence::Daily;
        master.recurrence_rule = Some(RecurrenceRule {
            end: RecurrenceEnd::Count(5),
            ..Default::default()
        });
        assert_eq!(
            call_json("upsert_event", serde_json::json!({ "event": master }))["ok"],
            true
        );

        // 2. Update + This on Dec 2 -> creates exception, adds exdate on master
        let mut ex_edit = master.clone();
        ex_edit.title = "Standup Special".into();
        ex_edit.start_date = d2;
        ex_edit.end_date = d2;
        ex_edit.start_min = 11 * 60;
        ex_edit.end_min = 11 * 60 + 30;
        let r_this = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": "rec-m1",
                "occurrence_date": "2026-12-02",
                "scope": "this",
                "op": "update",
                "event": ex_edit
            }),
        );
        assert_eq!(r_this["ok"], true);
        let ex_id = r_this["primary_event_id"].as_str().unwrap().to_string();
        assert_ne!(ex_id, "rec-m1");
        assert_eq!(r_this["can_undo"], true);

        // Verify Dec 2 returns the exception, NOT the master
        let dec2_evs = call_json("events_for_day", serde_json::json!({ "day": "2026-12-02" }));
        let dec2_arr = dec2_evs["events"].as_array().unwrap();
        assert!(dec2_arr.iter().any(|e| e["id"] == ex_id && e["title"] == "Standup Special"));
        assert!(!dec2_arr.iter().any(|e| e["id"] == "rec-m1"));

        // 3. Undo & Redo Update+This
        let u1 = call_json("undo", serde_json::json!({ "lang": "ja" }));
        assert_eq!(u1["ok"], true);
        assert_eq!(u1["applied"], true);
        assert_eq!(u1["label"], "この予定を保存");
        assert!(!u1["events"].as_array().unwrap().iter().any(|e| e["id"] == ex_id));

        let rd1 = call_json("redo", serde_json::json!({ "lang": "zh" }));
        assert_eq!(rd1["ok"], true);
        assert_eq!(rd1["applied"], true);
        assert!(rd1["events"].as_array().unwrap().iter().any(|e| e["id"] == ex_id));

        // 4. Update + All preserves standalone exception ex_id!
        let mut all_edit = master.clone();
        all_edit.title = "Team Standup".into();
        all_edit.start_date = d3;
        all_edit.end_date = d3;
        let r_all = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": "rec-m1",
                "occurrence_date": "2026-12-03",
                "scope": "all",
                "op": "update",
                "event": all_edit
            }),
        );
        assert_eq!(r_all["ok"], true);
        let evs_all = r_all["events"].as_array().unwrap();
        assert!(evs_all.iter().any(|e| e["id"] == "rec-m1" && e["title"] == "Team Standup"));
        assert!(evs_all.iter().any(|e| e["id"] == ex_id && e["title"] == "Standup Special"));

        // 5. ResetException deletes ex_id and restores Dec 2 on rec-m1
        let r_reset = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": ex_id,
                "occurrence_date": "2026-12-02",
                "scope": "this",
                "op": "reset_exception"
            }),
        );
        assert_eq!(r_reset["ok"], true);
        assert!(!r_reset["events"].as_array().unwrap().iter().any(|e| e["id"] == ex_id));
        let dec2_restored = call_json("events_for_day", serde_json::json!({ "day": "2026-12-02" }));
        assert!(dec2_restored["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == "rec-m1"));

        // 6. Update + Following on Dec 3 splits master into old (Dec 1..2) + new (Dec 3..5)
        let mut fol_edit = master.clone();
        fol_edit.title = "Standup v2".into();
        fol_edit.start_date = d3;
        fol_edit.end_date = d3;
        let r_fol = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": "rec-m1",
                "occurrence_date": "2026-12-03",
                "scope": "following",
                "op": "update",
                "event": fol_edit
            }),
        );
        assert_eq!(r_fol["ok"], true);
        let new_master_id = r_fol["primary_event_id"].as_str().unwrap().to_string();
        assert_ne!(new_master_id, "rec-m1");

        // 7. Delete + This on Dec 4 of new_master_id, then Delete + All on new_master_id + Undo
        let r_del_this = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": new_master_id,
                "occurrence_date": "2026-12-04",
                "scope": "this",
                "op": "delete"
            }),
        );
        assert_eq!(r_del_this["ok"], true);
        let dec4_evs = call_json("events_for_day", serde_json::json!({ "day": "2026-12-04" }));
        assert!(!dec4_evs["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == new_master_id));

        let r_del_all = call_json(
            "mutate_recurring_event",
            serde_json::json!({
                "master_id": new_master_id,
                "occurrence_date": "2026-12-03",
                "scope": "all",
                "op": "delete"
            }),
        );
        assert_eq!(r_del_all["ok"], true);
        assert!(!r_del_all["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == new_master_id));

        // Undo Delete+All restores new_master_id
        let u_del = call_json("undo", serde_json::json!({}));
        assert_eq!(u_del["ok"], true);
        assert!(u_del["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == new_master_id));

        // 8. parse_solve_nl + commit_nl preserves advanced recurrence_rule (including override)
        let nl_res = call_json(
            "parse_solve_nl",
            serde_json::json!({
                "input": "每周二、四 14:00 英语口语 共6次",
                "visible_days": ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"],
                "today": "2026-12-01",
                "now_mins": 540,
                "lang": "zh"
            }),
        );
        assert_eq!(nl_res["ok"], true);
        assert_eq!(nl_res["spec"]["recurrence"], "weekly");
        assert_eq!(nl_res["spec"]["recurrence_rule"]["by_weekdays"], (1 << 1) | (1 << 3));
        assert_eq!(nl_res["spec"]["recurrence_rule"]["end"]["type"], "count");
        assert_eq!(nl_res["spec"]["recurrence_rule"]["end"]["value"], 6);

        let commit_res = call_json(
            "commit_nl",
            serde_json::json!({
                "spec": nl_res["spec"],
                "candidate": nl_res["candidates"][0],
                "lang": "zh"
            }),
        );
        assert_eq!(commit_res["ok"], true);
        assert_eq!(commit_res["created"][0]["recurrence"], "weekly");
        assert_eq!(
            commit_res["created"][0]["recurrence_rule"]["by_weekdays"],
            (1 << 1) | (1 << 3)
        );
        let _ = d4;
    }
}
