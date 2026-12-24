use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::Mutex;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use day0_core::layout::{
    AdaptiveGridBlock, AllDaySpan, layout_all_day, layout_day_timed_adaptive,
};
use day0_core::lunar::lunar_short_label;
use day0_core::model::{AppLang, AppPrefs, CalendarColor, CalendarEvent, Recurrence, TodoItem};
use day0_core::nlp::{
    ParsedSchedule, SlotCandidate, parse_nl_schedule_at, solve_candidates,
};
use day0_core::storage::Day0Store;

static STORE: Mutex<Option<Day0Store>> = Mutex::new(None);

fn to_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new(r#"{"error":"invalid utf8"}"#).unwrap())
        .into_raw()
}

/// 统一 C-ABI 调度入口（Android `.so` / iOS 静态库 / Windows `.dll` 通用）。
/// 调用方必须通过 `day0_free_string` 释放返回的指针。
#[unsafe(no_mangle)]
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
        Ok(Err(err)) => to_c_string(
            serde_json::json!({ "ok": false, "error": err }).to_string(),
        ),
        Err(_) => to_c_string(r#"{"ok":false,"error":"rust panic"}"#.to_string()),
    }
}

/// 释放由 `day0_call` 分配的 C 字符串。
#[unsafe(no_mangle)]
pub extern "C" fn day0_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

fn with_store<T>(f: impl FnOnce(&Day0Store) -> Result<T, String>) -> Result<T, String> {
    let guard = STORE.lock().map_err(|_| "store lock poisoned".to_string())?;
    let store = guard
        .as_ref()
        .ok_or_else(|| "database not initialized; call init_db first".to_string())?;
    f(store)
}

#[derive(Deserialize)]
struct InitDbReq {
    path: String,
}

#[derive(Serialize)]
struct SnapshotResp {
    ok: bool,
    events: Vec<CalendarEvent>,
    todos: Vec<TodoItem>,
    prefs: AppPrefs,
}

#[derive(Deserialize)]
struct UpsertEventReq {
    event: CalendarEvent,
}

#[derive(Deserialize)]
struct DeleteReq {
    id: String,
}

#[derive(Deserialize)]
struct UpsertTodoReq {
    todo: TodoItem,
}

#[derive(Deserialize)]
struct SavePrefsReq {
    prefs: AppPrefs,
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
}

#[derive(Serialize)]
struct LayoutAdaptiveResp {
    ok: bool,
    all_day: Vec<AllDaySpan>,
    all_day_lanes: usize,
    columns: Vec<Vec<AdaptiveGridBlock>>,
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
    prep_mins: Option<Option<u16>>,
    followup_mins: Option<Option<u16>>,
    color: Option<CalendarColor>,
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
    candidate: SlotCandidate,
    #[serde(default)]
    lang: AppLang,
}

#[derive(Serialize)]
struct CommitNlResp {
    ok: bool,
    created: Vec<CalendarEvent>,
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

fn dispatch(method: &str, payload: &str) -> Result<String, String> {
    match method {
        "init_db" => {
            let req: InitDbReq =
                serde_json::from_str(payload).map_err(|e| format!("bad init_db req: {e}"))?;
            let store = Day0Store::open_at(req.path)?;
            let mut guard = STORE.lock().map_err(|_| "store lock poisoned".to_string())?;
            *guard = Some(store);
            Ok(r#"{"ok":true}"#.to_string())
        }
        "snapshot" => {
            let resp = with_store(|store| {
                Ok(SnapshotResp {
                    ok: true,
                    events: store.load_events(),
                    todos: store.load_todos(),
                    prefs: store.load_prefs(),
                })
            })?;
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "upsert_event" => {
            let req: UpsertEventReq =
                serde_json::from_str(payload).map_err(|e| format!("bad upsert_event: {e}"))?;
            with_store(|store| store.upsert_event(&req.event))?;
            Ok(r#"{"ok":true}"#.to_string())
        }
        "delete_event" => {
            let req: DeleteReq =
                serde_json::from_str(payload).map_err(|e| format!("bad delete_event: {e}"))?;
            with_store(|store| store.delete_event(&req.id))?;
            Ok(r#"{"ok":true}"#.to_string())
        }
        "upsert_todo" => {
            let req: UpsertTodoReq =
                serde_json::from_str(payload).map_err(|e| format!("bad upsert_todo: {e}"))?;
            with_store(|store| store.upsert_todo(&req.todo))?;
            Ok(r#"{"ok":true}"#.to_string())
        }
        "delete_todo" => {
            let req: DeleteReq =
                serde_json::from_str(payload).map_err(|e| format!("bad delete_todo: {e}"))?;
            with_store(|store| store.delete_todo(&req.id))?;
            Ok(r#"{"ok":true}"#.to_string())
        }
        "save_prefs" => {
            let req: SavePrefsReq =
                serde_json::from_str(payload).map_err(|e| format!("bad save_prefs: {e}"))?;
            with_store(|store| {
                store.save_prefs(&req.prefs);
                Ok(())
            })?;
            Ok(r#"{"ok":true}"#.to_string())
        }
        "layout_adaptive" => {
            let req: LayoutAdaptiveReq =
                serde_json::from_str(payload).map_err(|e| format!("bad layout_adaptive: {e}"))?;
            let hidden: HashSet<CalendarColor> = req.hidden_colors.into_iter().collect();
            let events = with_store(|store| Ok(store.load_events()))?;
            let visible: Vec<CalendarEvent> = events
                .into_iter()
                .filter(|e| !hidden.contains(&e.color))
                .collect();
            let (all_day, all_day_lanes) = layout_all_day(&visible, &req.days);
            let columns: Vec<Vec<AdaptiveGridBlock>> = req
                .days
                .iter()
                .map(|&d| {
                    layout_day_timed_adaptive(
                        &visible,
                        d,
                        req.focus_mask,
                        req.hour_height,
                        req.col_width,
                    )
                })
                .collect();
            let resp = LayoutAdaptiveResp {
                ok: true,
                all_day,
                all_day_lanes,
                columns,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
        }
        "parse_solve_nl" => {
            let req: ParseSolveNlReq =
                serde_json::from_str(payload).map_err(|e| format!("bad parse_solve_nl: {e}"))?;
            let mut spec = parse_nl_schedule_at(&req.input, req.today, req.now_mins, req.lang);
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
                spec.prep_mins = pm;
            }
            if let Some(fm) = req.followup_mins {
                spec.followup_mins = fm;
            }
            if let Some(col) = req.color {
                spec.color = col;
            }

            let hidden: HashSet<CalendarColor> = req.hidden_colors.into_iter().collect();
            let events = with_store(|store| Ok(store.load_events()))?;
            let visible: Vec<CalendarEvent> = events
                .into_iter()
                .filter(|e| !hidden.contains(&e.color))
                .collect();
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
        }
        "commit_nl_candidate" => {
            let req: CommitNlReq =
                serde_json::from_str(payload).map_err(|e| format!("bad commit_nl: {e}"))?;
            let (untitled, prep_suf, fu_suf) = match req.lang {
                AppLang::Zh => ("未命名", "准备", "收尾"),
                AppLang::Ja => ("無題", "準備", "振り返り"),
            };
            let title = if req.spec.title.trim().is_empty() {
                untitled.to_string()
            } else {
                req.spec.title.clone()
            };
            let cand = req.candidate;
            let base_notes = req.spec.composed_notes(req.lang);
            let mut batch: Vec<CalendarEvent> = Vec::with_capacity(3);
            if !req.spec.all_day {
                if let Some((ps, pe)) = cand.prep_slot {
                    batch.push(CalendarEvent {
                        id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                        title: format!("{title} · {prep_suf}"),
                        notes: String::new(),
                        start_date: cand.date,
                        end_date: cand.date,
                        all_day: false,
                        start_min: ps,
                        end_min: pe,
                        color: req.spec.color,
                        recurrence: Recurrence::None,
                        todo_id: None,
                        completed: false,
                        secondary: false,
                        icon: None,
                        solid_accent: false,
                        prep_mins: 0,
                        prep_kind: day0_core::model::PrepKind::None,
                        striped: false,
                        external_source: None,
                        external_id: None,
                    });
                }
            }
            batch.push(CalendarEvent {
                id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                title: title.clone(),
                notes: base_notes,
                start_date: cand.date,
                end_date: cand.date,
                all_day: req.spec.all_day,
                start_min: if req.spec.all_day { 0 } else { cand.start_min },
                end_min: if req.spec.all_day { 0 } else { cand.end_min },
                color: req.spec.color,
                recurrence: req.spec.recurrence,
                todo_id: None,
                completed: false,
                secondary: false,
                icon: None,
                solid_accent: false,
                prep_mins: if req.spec.all_day {
                    0
                } else {
                    req.spec.prep_mins.unwrap_or(0)
                },
                prep_kind: if req.spec.all_day || req.spec.prep_mins.is_none() {
                    day0_core::model::PrepKind::None
                } else {
                    req.spec.prep_kind.or_default_prep()
                },
                striped: false,
                external_source: None,
                external_id: None,
            });
            if !req.spec.all_day {
                if let Some((fs, fe)) = cand.followup_slot {
                    batch.push(CalendarEvent {
                        id: format!("ev-{}", uuid::Uuid::new_v4().simple()),
                        title: format!("{title} · {fu_suf}"),
                        notes: String::new(),
                        start_date: cand.date,
                        end_date: cand.date,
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
                        prep_kind: day0_core::model::PrepKind::None,
                        striped: false,
                        external_source: None,
                        external_id: None,
                    });
                }
            }
            with_store(|store| {
                for ev in &batch {
                    store.upsert_event(ev)?;
                }
                Ok(())
            })?;
            let resp = CommitNlResp {
                ok: true,
                created: batch,
            };
            serde_json::to_string(&resp).map_err(|e| e.to_string())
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
        _ => Err(format!("unknown method: {method}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_roundtrip_db_layout_and_nlp() {
        let tmp = std::env::temp_dir().join(format!("day0_ffi_test_{}.db", uuid::Uuid::new_v4().simple()));
        let init_json = serde_json::json!({ "path": tmp.to_string_lossy() }).to_string();
        assert_eq!(dispatch("init_db", &init_json).unwrap(), r#"{"ok":true}"#);

        let snap: serde_json::Value =
            serde_json::from_str(&dispatch("snapshot", "{}").unwrap()).unwrap();
        assert_eq!(snap["ok"], true);
        assert!(snap["events"].as_array().unwrap().len() >= 20);

        let nl_req = serde_json::json!({
            "input": "周二上午 粗剪评审 1小时 提前30分钟准备",
            "visible_days": ["2026-12-21", "2026-12-22", "2026-12-23"],
            "today": "2026-12-21",
            "now_mins": 480,
            "lang": "zh"
        })
        .to_string();
        let nl_res: serde_json::Value =
            serde_json::from_str(&dispatch("parse_solve_nl", &nl_req).unwrap()).unwrap();
        assert_eq!(nl_res["ok"], true);
        assert_eq!(nl_res["spec"]["title"], "粗剪评审");

        let _ = std::fs::remove_file(&tmp);
    }
}
