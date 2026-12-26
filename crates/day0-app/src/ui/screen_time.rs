use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration as StdDuration, Instant, SystemTime};

use chrono::{Datelike, Duration, Local, NaiveDate};
use gpui::{
    AnyElement, App, AppContext, BorderStyle, Bounds, Context, Corners, CursorStyle, Edges, Entity,
    Font, FontWeight, Hsla, ImageCache, ImageCacheError, ImageCacheItem, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, PaintQuad, ParentElement,
    Pixels, Point, RenderImage, Resource, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, TextAlign, TextRun, Window, canvas, div, image_cache, img, point,
    prelude::FluentBuilder, px, relative, rgb, size,
};
use crate::kit::spring;
use crate::kit::{Icon, StyledExt, h_flex, scroll::ScrollableElement, v_flex};
use gpui_kit_assets::IconName;

use day0_core::model::{
    AppLang, ScreenTimeRange, UiTheme, ViewMode, format_duration_ms, format_minutes, weekday_short,
};
use day0_core::screen_time::{
    AwayGap, BUCKET_GRANULARITIES, CategoryShare, ClipFlowScreenTimeReader, DAY_COL_OPTIONS,
    DayThreadSummary, MERGE_GAP_OPTIONS, MergedLaneBlock, ScreenTimeBlock, ScreenTimeDayData,
    ScreenTimeDaySummary, adaptive_bucket_mins_for_hour_height, normalize_bucket_mins,
    thread_accent_hex,
};

use crate::palette::Day0Palette;
use crate::ui::app::{Day0App, MAX_HOUR_HEIGHT, MIN_HOUR_HEIGHT, TIME_GUTTER_W};
use crate::ui::glass::{
    GlassColorBlob, glass_capsule_shadows, glass_panel_shadows, render_glass_ambient_layer,
    render_glass_top_rim, render_progressive_header_glass,
};
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_CONTROL, cascade_in, smoothstep};

const VERSION_CHECK_INTERVAL_SECS: f32 = 15.0;
const ERROR_RETRY_BACKOFF_SECS: u64 = 2;
const DAY_CACHE_MAX_ENTRIES: usize = 36;
const LANE_BLOCKS_CACHE_MAX_ENTRIES: usize = 8;
const IMAGE_CACHE_MAX_ENTRIES: usize = 48;
const AWAY_BAND_H: f32 = 30.0;
const LANE_TOP_PAD: f32 = 14.0;
const LANE_BOT_PAD: f32 = 28.0;
const ST_YEAR_CELL_H: f32 = 17.0;
const ST_YEAR_GAP: f32 = 3.0;
const ST_YEAR_ROW_STRIDE: f32 = ST_YEAR_CELL_H + ST_YEAR_GAP;
const ST_YEAR_GRID_H: f32 = 6.0 * ST_YEAR_CELL_H + 5.0 * ST_YEAR_GAP;

const ST_DAY_LABELS: [&str; 32] = [
    "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
];

thread_local! {
    /// 屏幕时间年视图当前悬停热力格 `(year, month_idx, slot)`，仅在跨格或离场时重绘，零静止开销。
    static ST_YEAR_HOVER_CELL: Cell<Option<(i32, usize, usize)>> = const { Cell::new(None) };
}

/// 屏幕时间周时间轴整点横线（单 `canvas` 批绘制 24 条 1px 水平分隔线，替代 7×24=168 个逐列 `div`）。
fn paint_st_week_hour_lines(hour_h: f32, grid_line_color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h_total = f32::from(bounds.size.height);
            if w <= 0.5 || h_total <= 0.5 || hour_h <= 1.0 {
                return;
            }
            for h in 1..=24usize {
                let y = oy + (h as f32 * hour_h - 1.0).max(0.0);
                window.paint_quad(PaintQuad {
                    bounds: Bounds::new(point(px(ox), px(y)), size(px(w), px(1.0))),
                    corner_radii: Corners::default(),
                    background: grid_line_color.into(),
                    border_widths: Edges::default(),
                    border_color: gpui::transparent_black(),
                    border_style: BorderStyle::Solid,
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn hit_test_st_year_cell(
    bounds: Bounds<Pixels>,
    pos: Point<Pixels>,
    leading_blanks: usize,
    days_in_month: usize,
) -> Option<usize> {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let lx = f32::from(pos.x - bounds.origin.x);
    let ly = f32::from(pos.y - bounds.origin.y);
    if lx < 0.0 || ly < 0.0 || lx >= w || ly >= h {
        return None;
    }
    let cell_w = ((w - 6.0 * ST_YEAR_GAP) / 7.0).max(0.0);
    if cell_w <= 0.0 {
        return None;
    }
    let col_stride = cell_w + ST_YEAR_GAP;
    let col = (lx / col_stride).floor() as usize;
    if col >= 7 || lx - col as f32 * col_stride > cell_w {
        return None;
    }
    let row = (ly / ST_YEAR_ROW_STRIDE).floor() as usize;
    if row >= 6 || ly - row as f32 * ST_YEAR_ROW_STRIDE > ST_YEAR_CELL_H {
        return None;
    }
    let slot = row * 7 + col;
    if slot < leading_blanks || slot >= leading_blanks + days_in_month {
        return None;
    }
    Some(slot)
}

type WakeCallback = Arc<dyn Fn() + Send + Sync>;
type WakeCallbackSlot = Arc<Mutex<Option<WakeCallback>>>;
type LaneBlocksCacheKey = (NaiveDate, usize, bool, u16, u64, AppLang);

/// 预计算的年视图单月热力模型（按 `(year, data_version, lang, summary_ready)` 缓存在内存中，零帧级 HashMap 重建）。
#[derive(Clone, Debug)]
pub struct YearMonthCardModel {
    pub month: u32,
    pub total_ms: i64,
    pub categories: Vec<CategoryShare>,
    pub leading_blanks: usize,
    pub days_in_month: u32,
    pub day_cells: Vec<(NaiveDate, Option<(u32, i64)>)>,
}

/// 屏幕时间专属有界 LRU 图标解码缓存（最多驻留 48 枚 `RenderImage`，淘汰与释放时立即卸载 GPU 纹理）。
pub struct ScreenTimeImageCache {
    max_entries: usize,
    tick: u64,
    entries: HashMap<u64, (ImageCacheItem, u64)>,
}

impl ScreenTimeImageCache {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_cx| Self {
            max_entries: IMAGE_CACHE_MAX_ENTRIES,
            tick: 0,
            entries: HashMap::with_capacity(IMAGE_CACHE_MAX_ENTRIES),
        });
        cx.observe_release(&entity, |cache, cx| {
            for (_, (item, _)) in std::mem::take(&mut cache.entries) {
                if let Some(Ok(image)) = item.get() {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        entity
    }

    #[allow(dead_code)]
    pub fn clear(&mut self, mut window: Option<&mut Window>, cx: &mut App) {
        for (_, (item, _)) in std::mem::take(&mut self.entries) {
            if let Some(Ok(image)) = item.get() {
                cx.drop_image(image, window.as_deref_mut());
            }
        }
        self.entries.shrink_to_fit();
        self.tick = 0;
    }
}

impl ImageCache for ScreenTimeImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = gpui::hash(resource);
        self.tick = self.tick.wrapping_add(1);
        let now_tick = self.tick;

        if let Some((item, last_used)) = self.entries.get_mut(&key) {
            *last_used = now_tick;
            return item.use_image(window);
        }

        while self.entries.len() >= self.max_entries {
            if let Some((&lru_key, _)) = self.entries.iter().min_by_key(|(_, (_, t))| *t) {
                if let Some((evicted, _)) = self.entries.remove(&lru_key) {
                    if let Some(Ok(image)) = evicted.get() {
                        cx.drop_image(image, Some(window));
                    }
                }
            } else {
                break;
            }
        }

        let item = ImageCacheItem::new(resource, cx);
        let res = item.use_image(window);
        self.entries.insert(key, (item, now_tick));
        res
    }
}

/// 读取本机 ClipFlow 启动时发布的 `runtime.json` 修改时间（仅在后台 `day0-st-worker` 线程调用）。
fn clipflow_runtime_json_mtime() -> Option<SystemTime> {
    for env_key in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let p = PathBuf::from(base).join("ClipFlow").join("runtime.json");
            if let Ok(meta) = std::fs::metadata(&p) {
                if let Ok(mt) = meta.modified() {
                    return Some(mt);
                }
            }
        }
    }
    None
}

struct OpenedInfo {
    data_dir: PathBuf,
    version: u64,
    latest_active: Option<NaiveDate>,
}

enum WorkerReq {
    Open {
        epoch: u64,
        override_dir: Option<String>,
        lang: AppLang,
    },
    PollVersion {
        epoch: u64,
        override_dir: Option<String>,
        lang: AppLang,
        force_reload_categories: bool,
    },
    QueryDays {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
        bucket: u16,
        lang: AppLang,
    },
    QuerySummaries {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
        lang: AppLang,
    },
    QueryActiveDays {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
    },
    ShrinkMemory,
}

enum WorkerResp {
    Opened {
        epoch: u64,
        result: Result<OpenedInfo, String>,
        runtime_json_mtime: Option<SystemTime>,
    },
    VersionPolled {
        epoch: u64,
        categories_updated: bool,
        version: Result<u64, String>,
        latest_active: Option<NaiveDate>,
        reopened: Option<Result<OpenedInfo, String>>,
        runtime_json_mtime: Option<SystemTime>,
    },
    DaysLoaded {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
        bucket: u16,
        lang: AppLang,
        result: Result<Vec<ScreenTimeDayData>, String>,
    },
    SummariesLoaded {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
        lang: AppLang,
        result: Result<HashMap<NaiveDate, ScreenTimeDaySummary>, String>,
    },
    ActiveDaysLoaded {
        epoch: u64,
        start: NaiveDate,
        end: NaiveDate,
        result: Result<HashSet<NaiveDate>, String>,
    },
}

fn notify_wake(wake_slot: &WakeCallbackSlot) {
    let cb = wake_slot.lock().ok().and_then(|g| g.clone());
    if let Some(cb) = cb {
        cb();
    }
}

fn send_worker_resp(
    resp_tx: &mpsc::Sender<WorkerResp>,
    wake_slot: &WakeCallbackSlot,
    resp: WorkerResp,
) {
    if resp_tx.send(resp).is_ok() {
        notify_wake(wake_slot);
    }
}

/// 单后台 OS 线程 `day0-st-worker`：独占 `ClipFlowScreenTimeReader`，执行全部 SQLite 与文件系统 I/O。
fn screen_time_worker_loop(
    req_rx: mpsc::Receiver<WorkerReq>,
    resp_tx: mpsc::Sender<WorkerResp>,
    wake_slot: WakeCallbackSlot,
) {
    let mut reader: Option<ClipFlowScreenTimeReader> = None;
    let mut last_version: u64 = 0;
    let mut runtime_json_mtime: Option<SystemTime> = None;

    while let Ok(req) = req_rx.recv() {
        match req {
            WorkerReq::Open {
                epoch,
                override_dir,
                lang,
            } => {
                runtime_json_mtime = clipflow_runtime_json_mtime();
                reader = None;
                last_version = 0;
                let result = match ClipFlowScreenTimeReader::open_best(override_dir.as_deref(), lang)
                {
                    Ok(r) => {
                        let version = r.data_version().unwrap_or(0);
                        let latest_active = r.latest_active_date();
                        let data_dir = r.data_dir().to_path_buf();
                        last_version = version;
                        reader = Some(r);
                        Ok(OpenedInfo {
                            data_dir,
                            version,
                            latest_active,
                        })
                    }
                    Err(err) => Err(err),
                };
                send_worker_resp(
                    &resp_tx,
                    &wake_slot,
                    WorkerResp::Opened {
                        epoch,
                        result,
                        runtime_json_mtime,
                    },
                );
            }
            WorkerReq::PollVersion {
                epoch,
                override_dir,
                lang,
                force_reload_categories,
            } => {
                let rt_mtime = clipflow_runtime_json_mtime();
                let runtime_changed = rt_mtime != runtime_json_mtime;
                if runtime_changed || reader.is_none() {
                    runtime_json_mtime = rt_mtime;
                    reader = None;
                    last_version = 0;
                    let reopened = match ClipFlowScreenTimeReader::open_best(
                        override_dir.as_deref(),
                        lang,
                    ) {
                        Ok(r) => {
                            let version = r.data_version().unwrap_or(0);
                            let latest_active = r.latest_active_date();
                            let data_dir = r.data_dir().to_path_buf();
                            last_version = version;
                            reader = Some(r);
                            Ok(OpenedInfo {
                                data_dir,
                                version,
                                latest_active,
                            })
                        }
                        Err(err) => Err(err),
                    };
                    let ver_res = reopened.as_ref().map(|i| i.version).map_err(Clone::clone);
                    let latest = reopened.as_ref().ok().and_then(|i| i.latest_active);
                    send_worker_resp(
                        &resp_tx,
                        &wake_slot,
                        WorkerResp::VersionPolled {
                            epoch,
                            categories_updated: false,
                            version: ver_res,
                            latest_active: latest,
                            reopened: Some(reopened),
                            runtime_json_mtime,
                        },
                    );
                } else if let Some(r) = reader.as_mut() {
                    r.set_lang(lang);
                    let categories_updated = if force_reload_categories {
                        r.reload_categories();
                        true
                    } else {
                        r.check_categories_updated()
                    };
                    let (version, latest_active) = match r.data_version() {
                        Ok(ver) => {
                            let latest = if ver != last_version {
                                last_version = ver;
                                r.latest_active_date()
                            } else {
                                None
                            };
                            (Ok(ver), latest)
                        }
                        Err(err) => (Err(err), None),
                    };
                    send_worker_resp(
                        &resp_tx,
                        &wake_slot,
                        WorkerResp::VersionPolled {
                            epoch,
                            categories_updated,
                            version,
                            latest_active,
                            reopened: None,
                            runtime_json_mtime,
                        },
                    );
                }
            }
            WorkerReq::QueryDays {
                epoch,
                start,
                end,
                bucket,
                lang,
            } => {
                let result = match reader.as_mut() {
                    Some(r) => {
                        r.set_lang(lang);
                        r.query_range_days(start, end, bucket)
                    }
                    None => Err("未连接到 ClipFlow 数据库".to_string()),
                };
                send_worker_resp(
                    &resp_tx,
                    &wake_slot,
                    WorkerResp::DaysLoaded {
                        epoch,
                        start,
                        end,
                        bucket,
                        lang,
                        result,
                    },
                );
            }
            WorkerReq::QuerySummaries {
                epoch,
                start,
                end,
                lang,
            } => {
                let result = match reader.as_mut() {
                    Some(r) => {
                        r.set_lang(lang);
                        r.query_daily_summaries(start, end)
                    }
                    None => Err("未连接到 ClipFlow 数据库".to_string()),
                };
                send_worker_resp(
                    &resp_tx,
                    &wake_slot,
                    WorkerResp::SummariesLoaded {
                        epoch,
                        start,
                        end,
                        lang,
                        result,
                    },
                );
            }
            WorkerReq::QueryActiveDays { epoch, start, end } => {
                let result = match reader.as_ref() {
                    Some(r) => r.query_active_days(start, end),
                    None => Err("未连接到 ClipFlow 数据库".to_string()),
                };
                send_worker_resp(
                    &resp_tx,
                    &wake_slot,
                    WorkerResp::ActiveDaysLoaded {
                        epoch,
                        start,
                        end,
                        result,
                    },
                );
            }
            WorkerReq::ShrinkMemory => {
                // 释放 SQLite WAL 连接、页缓存、分类器与图标路径表
                reader = None;
                last_version = 0;
            }
        }
    }
}

/// Day0 桌面端屏幕时间异步状态与按日期增量只读缓存层（UI 线程零 SQLite / 文件 I/O、有界缓存与 LRU 图标纹理管理）。
pub struct ScreenTimeRuntime {
    worker_tx: Option<mpsc::Sender<WorkerReq>>,
    worker_rx: Option<mpsc::Receiver<WorkerResp>>,
    wake_callback: WakeCallbackSlot,
    has_wake_cb: bool,
    override_dir: Option<String>,
    lang: AppLang,
    started_once: bool,
    connected: bool,
    generation: u64,
    data_dir: Option<PathBuf>,
    last_error: Option<String>,
    retry_after: Option<Instant>,
    last_version: u64,
    last_version_check: Option<Instant>,
    runtime_json_mtime: Option<SystemTime>,
    days_cache_lang: Option<AppLang>,
    active_bucket: u16,
    days_map: HashMap<(NaiveDate, u16), Arc<ScreenTimeDayData>>,
    lane_blocks_cache: HashMap<LaneBlocksCacheKey, Arc<Vec<Vec<MergedLaneBlock>>>>,
    summary_cache_key: Option<(NaiveDate, NaiveDate, u64, AppLang)>,
    summaries: HashMap<NaiveDate, ScreenTimeDaySummary>,
    year_cards_key: Option<(i32, u64, AppLang, bool)>,
    year_cards: Rc<Vec<YearMonthCardModel>>,
    active_days_key: Option<(NaiveDate, NaiveDate, u64)>,
    active_days: HashSet<NaiveDate>,
    latest_active: Option<NaiveDate>,
    in_flight_open: bool,
    in_flight_poll: bool,
    in_flight_days: HashSet<(NaiveDate, u16)>,
    in_flight_summaries: HashSet<(NaiveDate, NaiveDate, AppLang)>,
    in_flight_active_days: HashSet<(NaiveDate, NaiveDate)>,
    image_cache: RefCell<Option<Entity<ScreenTimeImageCache>>>,
    pub inspected: Option<(ScreenTimeBlock, Point<Pixels>)>,
    pub last_inspected: Option<(ScreenTimeBlock, Point<Pixels>)>,
    pub inspected_at: Option<Instant>,
    pub bucket_menu_open: bool,
    pub range_changed_at: Option<Instant>,
}

impl ScreenTimeRuntime {
    /// 懒加载构造：不启动后台线程、不打开 `chenocr.db`、零启动 I/O，直到首次进入屏幕时间或网格对照时再按需启动。
    pub fn new_lazy(override_dir: Option<String>, lang: AppLang) -> Self {
        Self {
            worker_tx: None,
            worker_rx: None,
            wake_callback: Arc::new(Mutex::new(None)),
            has_wake_cb: false,
            override_dir,
            lang,
            started_once: false,
            connected: false,
            generation: 0,
            data_dir: None,
            last_error: None,
            retry_after: None,
            last_version: 0,
            last_version_check: None,
            runtime_json_mtime: None,
            days_cache_lang: None,
            active_bucket: 30,
            days_map: HashMap::new(),
            lane_blocks_cache: HashMap::new(),
            summary_cache_key: None,
            summaries: HashMap::new(),
            year_cards_key: None,
            year_cards: Rc::new(Vec::new()),
            active_days_key: None,
            active_days: HashSet::new(),
            latest_active: None,
            in_flight_open: false,
            in_flight_poll: false,
            in_flight_days: HashSet::new(),
            in_flight_summaries: HashSet::new(),
            in_flight_active_days: HashSet::new(),
            image_cache: RefCell::new(None),
            inspected: None,
            last_inspected: None,
            inspected_at: None,
            bucket_menu_open: false,
            range_changed_at: None,
        }
    }

    /// 返回完全休眠的运行时（零文件 I/O、零后台线程、零 SQLite 连接、零缓存内存）。
    pub fn disabled() -> Self {
        Self::new_lazy(None, AppLang::Zh)
    }

    /// 安装后台工作线程完成应答后的即时 UI 唤醒回调（零轮询、零空闲 CPU）。
    #[allow(dead_code)]
    pub fn set_wake_callback(&mut self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.wake_callback.lock() {
            *guard = Some(cb);
        }
        self.has_wake_cb = true;
    }

    pub fn has_wake_callback(&self) -> bool {
        self.has_wake_cb
    }

    fn sync_override_dir(&mut self, override_dir: Option<&str>) {
        if self.override_dir.as_deref() != override_dir {
            self.override_dir = override_dir.map(ToOwned::to_owned);
        }
    }

    /// 按需启动单一后台线程 `day0-st-worker`，并在新线程首次启动时立即排入异步 `Open` 请求。
    pub fn ensure_worker_started(&mut self) {
        if self.worker_tx.is_some() {
            return;
        }
        self.started_once = true;
        let (req_tx, req_rx) = mpsc::channel::<WorkerReq>();
        let (resp_tx, resp_rx) = mpsc::channel::<WorkerResp>();
        let wake_slot = Arc::clone(&self.wake_callback);
        match std::thread::Builder::new()
            .name("day0-st-worker".to_string())
            .spawn(move || screen_time_worker_loop(req_rx, resp_tx, wake_slot))
        {
            Ok(_) => {
                self.worker_tx = Some(req_tx);
                self.worker_rx = Some(resp_rx);
                self.in_flight_open = true;
                self.send_req(WorkerReq::Open {
                    epoch: self.generation,
                    override_dir: self.override_dir.clone(),
                    lang: self.lang,
                });
            }
            Err(err) => {
                self.last_error = Some(format!("启动屏幕时间后台线程失败：{err}"));
                self.retry_after =
                    Some(Instant::now() + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS));
            }
        }
    }

    fn send_req(&mut self, req: WorkerReq) -> bool {
        let Some(tx) = self.worker_tx.as_ref() else {
            return false;
        };
        if tx.send(req).is_ok() {
            true
        } else {
            self.shutdown_worker_handles();
            false
        }
    }

    fn shutdown_worker_handles(&mut self) {
        self.worker_tx = None;
        self.worker_rx = None;
        self.in_flight_open = false;
        self.in_flight_poll = false;
        self.in_flight_days.clear();
        self.in_flight_summaries.clear();
        self.in_flight_active_days.clear();
    }

    pub fn is_loading(&self) -> bool {
        self.in_flight_open
            || !self.in_flight_days.is_empty()
            || !self.in_flight_summaries.is_empty()
            || !self.in_flight_active_days.is_empty()
    }

    pub fn is_connecting(&self) -> bool {
        self.in_flight_open
    }

    /// 懒创建并返回有界 LRU 图标缓存实体（支持 `&self` 渲染路径直接复用）。
    pub fn image_cache_entity(&self, cx: &mut App) -> Entity<ScreenTimeImageCache> {
        let mut slot = self.image_cache.borrow_mut();
        slot.get_or_insert_with(|| ScreenTimeImageCache::new(cx))
            .clone()
    }

    /// 显式立即清空有界图标纹理缓存并释放 GPU 资源。
    #[allow(dead_code)]
    pub fn clear_image_cache(&mut self, window: Option<&mut Window>, cx: &mut App) {
        if let Some(cache) = self.image_cache.get_mut().take() {
            cache.update(cx, |c, cx| c.clear(window, cx));
        }
    }

    /// 非阻塞排空所有已就绪的后台应答；返回是否有状态更新。
    pub fn drain_replies(&mut self) -> bool {
        let mut replies = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = self.worker_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(resp) => replies.push(resp),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.shutdown_worker_handles();
        }
        if replies.is_empty() {
            return false;
        }
        let mut changed = false;
        let mut need_async_reconnect = false;

        for resp in replies {
            match resp {
                WorkerResp::Opened {
                    epoch,
                    result,
                    runtime_json_mtime,
                } => {
                    self.in_flight_open = false;
                    if epoch != self.generation {
                        continue;
                    }
                    changed = true;
                    self.runtime_json_mtime = runtime_json_mtime;
                    match result {
                        Ok(info) => {
                            self.connected = true;
                            self.data_dir = Some(info.data_dir);
                            self.last_version = info.version;
                            self.last_version_check = Some(Instant::now());
                            self.latest_active = info.latest_active;
                            self.last_error = None;
                            self.retry_after = None;
                        }
                        Err(err) => {
                            self.connected = false;
                            self.data_dir = None;
                            self.last_error = Some(err);
                            self.retry_after = Some(
                                Instant::now() + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS),
                            );
                        }
                    }
                }
                WorkerResp::VersionPolled {
                    epoch,
                    categories_updated,
                    version,
                    latest_active,
                    reopened,
                    runtime_json_mtime,
                } => {
                    self.in_flight_poll = false;
                    if epoch != self.generation {
                        continue;
                    }
                    self.runtime_json_mtime = runtime_json_mtime;
                    if let Some(reopen_res) = reopened {
                        changed = true;
                        self.days_map.clear();
                        self.lane_blocks_cache.clear();
                        self.summary_cache_key = None;
                        self.summaries.clear();
                        self.year_cards_key = None;
                        self.year_cards = Rc::new(Vec::new());
                        self.active_days_key = None;
                        self.active_days.clear();
                        match reopen_res {
                            Ok(info) => {
                                self.connected = true;
                                self.data_dir = Some(info.data_dir);
                                self.last_version = info.version;
                                self.last_version_check = Some(Instant::now());
                                self.latest_active = info.latest_active;
                                self.last_error = None;
                                self.retry_after = None;
                            }
                            Err(err) => {
                                self.connected = false;
                                self.data_dir = None;
                                self.last_error = Some(err);
                                self.retry_after = Some(
                                    Instant::now()
                                        + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS),
                                );
                            }
                        }
                        continue;
                    }
                    if categories_updated {
                        changed = true;
                        self.days_map.clear();
                        self.lane_blocks_cache.clear();
                        self.summary_cache_key = None;
                        self.year_cards_key = None;
                        self.active_days_key = None;
                    }
                    match version {
                        Ok(ver) => {
                            self.last_error = None;
                            if ver != self.last_version {
                                changed = true;
                                self.last_version = ver;
                                let today = Local::now().date_naive();
                                let yesterday = today - Duration::days(1);
                                for b in BUCKET_GRANULARITIES {
                                    self.days_map.remove(&(today, b));
                                    self.days_map.remove(&(yesterday, b));
                                }
                                self.lane_blocks_cache
                                    .retain(|k, _| k.0 != today && k.0 != yesterday);
                                self.summary_cache_key = None;
                                self.year_cards_key = None;
                                self.active_days_key = None;
                                if let Some(latest) = latest_active {
                                    self.latest_active = Some(latest);
                                }
                            }
                        }
                        Err(err) => {
                            changed = true;
                            self.last_error = Some(err);
                            if self.retry_after.is_none_or(|t| Instant::now() >= t) {
                                need_async_reconnect = true;
                            }
                        }
                    }
                }
                WorkerResp::DaysLoaded {
                    epoch,
                    start,
                    end,
                    bucket,
                    lang,
                    result,
                } => {
                    let mut c = start;
                    while c <= end {
                        self.in_flight_days.remove(&(c, bucket));
                        c += Duration::days(1);
                    }
                    if epoch != self.generation {
                        continue;
                    }
                    changed = true;
                    match result {
                        Ok(list) => {
                            self.last_error = None;
                            self.retry_after = None;
                            if self.days_cache_lang == Some(lang) {
                                for d in list {
                                    let d_date = d.date;
                                    if d.total_active_ms > 0
                                        && self.latest_active.is_none_or(|l| d_date > l)
                                    {
                                        self.latest_active = Some(d_date);
                                    }
                                    self.lane_blocks_cache.retain(|k, _| k.0 != d_date);
                                    self.days_map.insert((d_date, bucket), Arc::new(d));
                                }
                                if self.days_map.len() > DAY_CACHE_MAX_ENTRIES {
                                    let keep = DAY_CACHE_MAX_ENTRIES.saturating_sub(6);
                                    let mut keys: Vec<(NaiveDate, u16)> =
                                        self.days_map.keys().copied().collect();
                                    keys.sort_by_key(|&(d, b)| {
                                        (b != self.active_bucket, (d - end).num_days().abs())
                                    });
                                    for stale in keys.into_iter().skip(keep) {
                                        self.days_map.remove(&stale);
                                        self.lane_blocks_cache.retain(|k, _| k.0 != stale.0);
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            if self.connected {
                                self.last_error = Some(err);
                                self.retry_after = Some(
                                    Instant::now()
                                        + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS),
                                );
                            }
                        }
                    }
                }
                WorkerResp::SummariesLoaded {
                    epoch,
                    start,
                    end,
                    lang,
                    result,
                } => {
                    self.in_flight_summaries.remove(&(start, end, lang));
                    if epoch != self.generation {
                        continue;
                    }
                    changed = true;
                    match result {
                        Ok(map) => {
                            self.last_error = None;
                            self.retry_after = None;
                            self.summaries = map;
                            self.summary_cache_key = Some((start, end, self.last_version, lang));
                            self.year_cards_key = None;
                        }
                        Err(err) => {
                            if self.connected {
                                self.last_error = Some(err);
                                self.retry_after = Some(
                                    Instant::now()
                                        + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS),
                                );
                            }
                        }
                    }
                }
                WorkerResp::ActiveDaysLoaded {
                    epoch,
                    start,
                    end,
                    result,
                } => {
                    self.in_flight_active_days.remove(&(start, end));
                    if epoch != self.generation {
                        continue;
                    }
                    changed = true;
                    match result {
                        Ok(set) => {
                            self.active_days = set;
                            self.active_days_key = Some((start, end, self.last_version));
                        }
                        Err(err) => {
                            if self.connected {
                                self.last_error = Some(err);
                                self.retry_after = Some(
                                    Instant::now()
                                        + StdDuration::from_secs(ERROR_RETRY_BACKOFF_SECS),
                                );
                            }
                        }
                    }
                }
            }
        }

        if need_async_reconnect {
            let dir = self.override_dir.clone();
            let lang = self.lang;
            self.reconnect(dir.as_deref(), lang);
        }

        changed
    }

    /// 离开屏幕时间视图时释放全部数据缓存、泳道缓存、图标纹理缓存，并通知后台线程释放 SQLite 内存后关闭空闲线程。
    pub fn evict_inactive_caches(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.days_map.clear();
        self.days_map.shrink_to_fit();
        self.lane_blocks_cache.clear();
        self.lane_blocks_cache.shrink_to_fit();
        self.summary_cache_key = None;
        self.summaries.clear();
        self.summaries.shrink_to_fit();
        self.year_cards_key = None;
        self.year_cards = Rc::new(Vec::new());
        self.active_days_key = None;
        self.active_days.clear();
        self.active_days.shrink_to_fit();
        self.inspected = None;
        self.last_inspected = None;
        self.bucket_menu_open = false;
        // 丢弃 `Entity<ScreenTimeImageCache>` 触发 GPUI `observe_release`，自动卸载全部已解码纹理
        *self.image_cache.get_mut() = None;

        if let Some(tx) = self.worker_tx.as_ref() {
            let _ = tx.send(WorkerReq::ShrinkMemory);
        }
        self.shutdown_worker_handles();
        self.connected = false;
        self.last_version_check = None;
    }

    /// 立即断开 SQLite WAL 连接并释放全部缓存容器与后台线程。
    pub fn disconnect_and_clear(&mut self) {
        self.evict_inactive_caches();
        self.started_once = false;
        self.connected = false;
        self.data_dir = None;
        self.last_error = None;
        self.retry_after = None;
        self.last_version = 0;
        self.last_version_check = None;
        self.runtime_json_mtime = None;
        self.days_cache_lang = None;
        self.latest_active = None;
        self.inspected_at = None;
        self.range_changed_at = None;
    }

    /// 100% 非阻塞发起异步重连：清空缓存并在 `day0-st-worker` 线程探测并打开 ClipFlow 数据库。
    pub fn reconnect(&mut self, override_dir: Option<&str>, lang: AppLang) -> bool {
        self.override_dir = override_dir.map(ToOwned::to_owned);
        self.lang = lang;
        self.generation = self.generation.wrapping_add(1);
        self.days_cache_lang = None;
        self.days_map.clear();
        self.lane_blocks_cache.clear();
        self.summary_cache_key = None;
        self.summaries.clear();
        self.year_cards_key = None;
        self.year_cards = Rc::new(Vec::new());
        self.active_days_key = None;
        self.active_days.clear();
        self.in_flight_days.clear();
        self.in_flight_summaries.clear();
        self.in_flight_active_days.clear();
        self.in_flight_poll = false;
        self.latest_active = None;
        self.connected = false;
        self.data_dir = None;
        self.last_version = 0;
        self.last_error = None;
        self.retry_after = None;

        let already_running = self.worker_tx.is_some();
        self.ensure_worker_started();
        if already_running {
            self.in_flight_open = true;
            self.send_req(WorkerReq::Open {
                epoch: self.generation,
                override_dir: self.override_dir.clone(),
                lang,
            });
        }
        false
    }

    /// 30 秒后台心跳自动探测（100% 非阻塞）：仅在先前已主动请求过连接且当前未连接时静默排队异步重连。
    pub fn try_auto_reconnect(&mut self, override_dir: Option<&str>, lang: AppLang) -> bool {
        let was_connected = self.connected;
        self.drain_replies();
        if !was_connected && self.connected {
            return true;
        }
        if !self.started_once {
            return false;
        }
        if self.connected {
            return false;
        }
        if self.in_flight_open || self.retry_after.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        self.reconnect(override_dir, lang);
        false
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn data_dir_path(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    pub fn data_dir_display(&self) -> Option<String> {
        self.data_dir.as_ref().map(|p| p.display().to_string())
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn latest_active_date(&self) -> Option<NaiveDate> {
        self.latest_active
    }

    pub fn is_active_day(&self, date: NaiveDate) -> bool {
        self.active_days.contains(&date)
    }

    pub fn sync_lang(&mut self, lang: AppLang) {
        self.lang = lang;
    }

    /// 最多每 15 秒向后台线程排入一次 `PRAGMA data_version` + `categories.json` / `runtime.json` 检测（UI 线程零 I/O）。
    pub fn maybe_poll_version(&mut self, override_dir: Option<&str>, lang: AppLang, force: bool) {
        self.drain_replies();
        self.sync_override_dir(override_dir);
        self.lang = lang;
        if !self.connected && !self.started_once {
            return;
        }
        let due = force
            || self
                .last_version_check
                .is_none_or(|t| t.elapsed().as_secs_f32() >= VERSION_CHECK_INTERVAL_SECS);
        if !due || self.in_flight_poll || self.in_flight_open {
            return;
        }
        self.last_version_check = Some(Instant::now());
        self.ensure_worker_started();
        if self.in_flight_open {
            // 新启动的工作线程已排入 `Open`，无需重复 `PollVersion`
            return;
        }
        self.in_flight_poll = true;
        let epoch = self.generation;
        let dir = self.override_dir.clone();
        self.send_req(WorkerReq::PollVersion {
            epoch,
            override_dir: dir,
            lang,
            force_reload_categories: false,
        });
    }

    /// 100% 非阻塞按日期增量预热 `[start, end]`：命中热缓存 O(1) 返回，缺失日期去重后排入后台线程。
    pub fn ensure_days_range(
        &mut self,
        start: NaiveDate,
        end: NaiveDate,
        bucket_mins: u16,
        lang: AppLang,
        override_dir: Option<&str>,
    ) {
        self.drain_replies();
        self.sync_lang(lang);
        self.sync_override_dir(override_dir);
        self.maybe_poll_version(override_dir, lang, false);
        if !self.connected {
            return;
        }
        let bucket = normalize_bucket_mins(bucket_mins);
        if self.days_cache_lang != Some(lang) {
            self.days_map.clear();
            self.lane_blocks_cache.clear();
            self.in_flight_days.clear();
            self.days_cache_lang = Some(lang);
        }
        self.active_bucket = bucket;

        let mut miss_min: Option<NaiveDate> = None;
        let mut miss_max: Option<NaiveDate> = None;
        let mut cursor = start;
        while cursor <= end {
            if !self.days_map.contains_key(&(cursor, bucket))
                && !self.in_flight_days.contains(&(cursor, bucket))
            {
                miss_min = Some(miss_min.map_or(cursor, |m| m.min(cursor)));
                miss_max = Some(miss_max.map_or(cursor, |m| m.max(cursor)));
            }
            cursor += Duration::days(1);
        }
        let (Some(q_start), Some(q_end)) = (miss_min, miss_max) else {
            return;
        };
        if self.retry_after.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.ensure_worker_started();
        let mut mark = q_start;
        while mark <= q_end {
            if !self.days_map.contains_key(&(mark, bucket)) {
                self.in_flight_days.insert((mark, bucket));
            }
            mark += Duration::days(1);
        }
        let epoch = self.generation;
        self.send_req(WorkerReq::QueryDays {
            epoch,
            start: q_start,
            end: q_end,
            bucket,
            lang,
        });
    }

    pub fn has_summaries_for(&self, start: NaiveDate, end: NaiveDate, lang: AppLang) -> bool {
        self.summary_cache_key == Some((start, end, self.last_version, lang))
    }

    /// 100% 非阻塞预热日汇总（月视图 / 年视图）。
    pub fn ensure_summaries_range(
        &mut self,
        start: NaiveDate,
        end: NaiveDate,
        lang: AppLang,
        override_dir: Option<&str>,
    ) {
        self.drain_replies();
        self.sync_lang(lang);
        self.sync_override_dir(override_dir);
        self.maybe_poll_version(override_dir, lang, false);
        if !self.connected {
            return;
        }
        let key = (start, end, self.last_version, lang);
        if self.summary_cache_key == Some(key) {
            return;
        }
        if self.in_flight_summaries.contains(&(start, end, lang)) {
            return;
        }
        if self.retry_after.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.ensure_worker_started();
        self.in_flight_summaries.insert((start, end, lang));
        let epoch = self.generation;
        self.send_req(WorkerReq::QuerySummaries {
            epoch,
            start,
            end,
            lang,
        });
    }

    /// 预计算并缓存整年 12 个月热力卡片（零帧级 HashMap 聚合，汇总就绪后自动重算一次）。
    pub fn ensure_year_cards(
        &mut self,
        year: i32,
        lang: AppLang,
        override_dir: Option<&str>,
    ) -> Rc<Vec<YearMonthCardModel>> {
        let y_start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        let y_end = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        self.ensure_summaries_range(y_start, y_end, lang, override_dir);

        let summary_ready = self.summary_cache_key == Some((y_start, y_end, self.last_version, lang));
        let key = (year, self.last_version, lang, summary_ready);
        if self.year_cards_key == Some(key) {
            return Rc::clone(&self.year_cards);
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
                if let Some(sum) = self.summaries.get(&d) {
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
            categories.sort_by(|a, b| {
                b.duration_ms
                    .cmp(&a.duration_ms)
                    .then_with(|| a.category_id.cmp(&b.category_id))
            });

            months.push(YearMonthCardModel {
                month: m,
                total_ms,
                categories,
                leading_blanks,
                days_in_month,
                day_cells,
            });
        }
        self.year_cards = Rc::new(months);
        self.year_cards_key = Some(key);
        Rc::clone(&self.year_cards)
    }

    #[allow(dead_code)]
    pub fn year_cards(&self) -> &[YearMonthCardModel] {
        &self.year_cards
    }

    /// 100% 非阻塞缓存当前侧边迷你月历前后 3 个月内所有有屏幕时间记录的日期。
    pub fn ensure_active_days_around(&mut self, mini_month: NaiveDate) {
        self.drain_replies();
        if !self.connected {
            return;
        }
        let start = mini_month - Duration::days(45);
        let end = mini_month + Duration::days(75);
        let key = (start, end, self.last_version);
        if self.active_days_key == Some(key) {
            return;
        }
        if self.in_flight_active_days.contains(&(start, end)) {
            return;
        }
        if self.retry_after.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.ensure_worker_started();
        self.in_flight_active_days.insert((start, end));
        let epoch = self.generation;
        self.send_req(WorkerReq::QueryActiveDays { epoch, start, end });
    }

    /// 按 `(day, top_count, include_rest, merge_mins, data_version, lang)` 记忆化日视图泳道合并块，稳态/滚动/悬停帧零重算。
    pub fn get_or_build_lane_blocks(
        &mut self,
        day: NaiveDate,
        day_data: &ScreenTimeDayData,
        top_count: usize,
        include_rest: bool,
        merge_mins: u16,
        lang: AppLang,
    ) -> Arc<Vec<Vec<MergedLaneBlock>>> {
        let key = (day, top_count, include_rest, merge_mins, self.last_version, lang);
        if let Some(cached) = self.lane_blocks_cache.get(&key) {
            return Arc::clone(cached);
        }
        let top_keys: Vec<String> = day_data.threads[..top_count]
            .iter()
            .map(|t| t.key.clone())
            .collect();
        let built = Arc::new(day_data.build_lane_blocks(&top_keys, include_rest, merge_mins));
        if self.lane_blocks_cache.len() >= LANE_BLOCKS_CACHE_MAX_ENTRIES {
            self.lane_blocks_cache.clear();
        }
        self.lane_blocks_cache.insert(key, Arc::clone(&built));
        built
    }

    pub fn day_data(&self, date: NaiveDate) -> Option<&Arc<ScreenTimeDayData>> {
        self.days_map.get(&(date, self.active_bucket))
    }

    pub fn day_summary(&self, date: NaiveDate) -> Option<&ScreenTimeDaySummary> {
        self.summaries.get(&date)
    }

    /// 100% 非阻塞强制刷新：后台重载 `categories.json` 并立即检测 WAL 版本。
    pub fn force_refresh(&mut self, override_dir: Option<&str>, lang: AppLang) {
        self.override_dir = override_dir.map(ToOwned::to_owned);
        self.lang = lang;
        self.generation = self.generation.wrapping_add(1);
        self.days_map.clear();
        self.lane_blocks_cache.clear();
        self.summary_cache_key = None;
        self.year_cards_key = None;
        self.active_days_key = None;
        self.in_flight_days.clear();
        self.in_flight_summaries.clear();
        self.in_flight_active_days.clear();
        self.in_flight_poll = false;
        self.last_version_check = Some(Instant::now());

        let already_running = self.worker_tx.is_some();
        self.ensure_worker_started();
        if already_running && !self.in_flight_open {
            self.in_flight_poll = true;
            let epoch = self.generation;
            let dir = self.override_dir.clone();
            self.send_req(WorkerReq::PollVersion {
                epoch,
                override_dir: dir,
                lang,
                force_reload_categories: true,
            });
        }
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

/// 按 WCAG 相对亮度判定彩色热力单元格在指定背景与透明度叠加后的高对比文字色。
fn heatmap_cell_text_color(color_hex: u32, alpha: f32, dark: bool) -> Hsla {
    let r = ((color_hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color_hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (color_hex & 0xFF) as f32 / 255.0;
    let bg = if dark { 0.12_f32 } else { 0.98_f32 };
    let br = r * alpha + bg * (1.0 - alpha);
    let bg_c = g * alpha + bg * (1.0 - alpha);
    let bb = b * alpha + bg * (1.0 - alpha);
    let lum = 0.2126 * br + 0.7152 * bg_c + 0.0722 * bb;
    if lum < 0.54 {
        gpui::white().alpha(0.95)
    } else {
        Hsla::from(rgb(0x1A1E28)).alpha(0.90)
    }
}

/// 将合并后的简洁版泳道色块转为完整 `ScreenTimeBlock`，复用磨砂详情浮卡与「转为日程」。
fn merged_lane_to_inspector_block(blk: &MergedLaneBlock) -> ScreenTimeBlock {
    let mut out = blk.representative.to_inspector_block();
    let start_min = (blk.start_min_f.floor() as u16).min(23 * 60 + 55);
    let end_min = (blk.end_min_f.ceil() as u16)
        .max(start_min + 1)
        .min(24 * 60);
    out.start_min = start_min;
    out.end_min = end_min;
    out.active_ms = blk.active_ms;
    out.dominant_cat_name = blk.thread_name.clone();
    out.primary_title = (!blk.title.is_empty()).then(|| blk.title.clone());
    if let Some(c0) = out.categories.first_mut() {
        c0.duration_ms = blk.active_ms;
    }
    if let Some(a0) = out.apps.first_mut() {
        a0.duration_ms = blk.active_ms;
        a0.primary_title = out.primary_title.clone();
        if let Some(d0) = a0.domains.first_mut() {
            d0.duration_ms = blk.active_ms;
        }
    }
    out
}

/// 简洁版日视图时间坐标映射器（支持「折叠离开」与「全天 24h」两种模式，严格单调零重叠）。
struct FoldedBand {
    start_min: f32,
    end_min: f32,
    duration_ms: i64,
    y_top: f32,
}

struct LaneTimeMapper {
    win_start_min: f32,
    win_end_min: f32,
    hour_h: f32,
    top_pad: f32,
    bands: Vec<FoldedBand>,
    total_h: f32,
}

impl LaneTimeMapper {
    fn build(
        win_start_min: f32,
        win_end_min: f32,
        gaps: &[AwayGap],
        hour_h: f32,
        fold_away: bool,
    ) -> Self {
        let px_per_min = hour_h / 60.0;
        if !fold_away {
            return Self {
                win_start_min: 0.0,
                win_end_min: 1440.0,
                hour_h,
                top_pad: 0.0,
                bands: Vec::new(),
                total_h: hour_h * 24.0,
            };
        }

        let mut bands = Vec::new();
        let mut cursor_min = win_start_min;
        let mut cursor_y = LANE_TOP_PAD;
        for g in gaps {
            let gs = g.start_min_f.max(win_start_min + 2.0);
            let ge = g.end_min_f.min(win_end_min - 2.0);
            if ge <= gs + 1.0 || gs <= cursor_min {
                continue;
            }
            cursor_y += (gs - cursor_min) * px_per_min;
            bands.push(FoldedBand {
                start_min: gs,
                end_min: ge,
                duration_ms: g.duration_ms,
                y_top: cursor_y,
            });
            cursor_y += AWAY_BAND_H;
            cursor_min = ge;
        }
        cursor_y += (win_end_min - cursor_min).max(0.0) * px_per_min + LANE_BOT_PAD;

        Self {
            win_start_min,
            win_end_min,
            hour_h,
            top_pad: LANE_TOP_PAD,
            bands,
            total_h: cursor_y.max(240.0),
        }
    }

    fn y_of(&self, min: f32) -> f32 {
        let px_per_min = self.hour_h / 60.0;
        let m = min.clamp(self.win_start_min, self.win_end_min);
        let mut c_min = self.win_start_min;
        let mut c_y = self.top_pad;
        for b in &self.bands {
            if m <= b.start_min {
                return c_y + (m - c_min) * px_per_min;
            }
            if m < b.end_min {
                let frac = (m - b.start_min) / (b.end_min - b.start_min).max(0.01);
                return b.y_top + frac * AWAY_BAND_H;
            }
            c_min = b.end_min;
            c_y = b.y_top + AWAY_BAND_H;
        }
        c_y + (m - c_min) * px_per_min
    }

    fn is_inside_folded_band(&self, min: f32) -> bool {
        self.bands
            .iter()
            .any(|b| min > b.start_min - 5.0 && min < b.end_min + 5.0)
    }

    fn crosses_band(&self, a_end: f32, b_start: f32) -> bool {
        self.bands
            .iter()
            .any(|b| b.end_min > a_end && b.start_min < b_start)
    }
}

/// 计算包含 `date` 的当周周一（Mon–Sun 周视图统一基线）。
pub fn monday_of_week(date: NaiveDate) -> NaiveDate {
    let offset = date.weekday().num_days_from_monday() as i64;
    date - Duration::days(offset)
}

/// 生成 35 或 42 天月视图网格（从当月 1 号所在周一到满 5 或 6 行周日）。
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
    /// 按当前视图模式与日期范围非阻塞预热只读缓存（在 `Day0App::render` 顶部调用，自动排空后台应答、零 UI 阻塞）。
    pub(crate) fn ensure_active_screen_time_loaded(&mut self) {
        self.screen_time.drain_replies();
        if !self.prefs.screen_time_enabled {
            return;
        }
        let active_view = self.prefs.view_mode == ViewMode::ScreenTime
            || (self.prefs.view_mode == ViewMode::Grid && self.prefs.grid_compare_screen_time);
        if !active_view {
            return;
        }
        let lang = self.prefs.lang;
        if !self.screen_time.is_connected() {
            if !self.screen_time.is_connecting()
                && self
                    .screen_time
                    .retry_after
                    .is_none_or(|t| Instant::now() >= t)
            {
                self.screen_time
                    .sync_override_dir(self.prefs.clipflow_data_dir.as_deref());
                self.screen_time.lang = lang;
                self.screen_time.ensure_worker_started();
            }
            return;
        }
        if self.prefs.sidebar_open {
            self.screen_time.ensure_active_days_around(self.mini_month);
        }
        let bucket = self.effective_screen_time_bucket_mins();
        let override_dir = self.prefs.clipflow_data_dir.as_deref();
        match self.prefs.view_mode {
            ViewMode::ScreenTime => match self.prefs.screen_time_range {
                ScreenTimeRange::Day => {
                    self.screen_time.ensure_days_range(
                        self.anchor_date,
                        self.anchor_date,
                        bucket,
                        lang,
                        override_dir,
                    );
                }
                ScreenTimeRange::Week => {
                    let mon = monday_of_week(self.anchor_date);
                    self.screen_time.ensure_days_range(
                        mon,
                        mon + Duration::days(6),
                        bucket,
                        lang,
                        override_dir,
                    );
                }
                ScreenTimeRange::Month => {
                    let (start, end, _) =
                        month_grid_days(self.anchor_date.year(), self.anchor_date.month());
                    self.screen_time
                        .ensure_summaries_range(start, end, lang, override_dir);
                }
                ScreenTimeRange::Year => {
                    let y = self.anchor_date.year();
                    let _ = self
                        .screen_time
                        .ensure_year_cards(y, lang, override_dir);
                }
            },
            ViewMode::Grid if self.prefs.grid_compare_screen_time => {
                if self.anchor_date > self.today {
                    return;
                }
                let count = self.prefs.days_count.clamp(1, 14) as i64;
                let end = (self.anchor_date + Duration::days(count - 1)).min(self.today);
                self.screen_time.ensure_days_range(
                    self.anchor_date,
                    end,
                    bucket,
                    lang,
                    override_dir,
                );
            }
            _ => {}
        }
    }

    /// 屏幕时间模式下判断是否还能向「未来」翻页（防止翻到无记录的未来空白页）。
    pub(crate) fn screen_time_can_go_next(&self) -> bool {
        let anchor = self.anchor_date;
        let today = self.today;
        match self.prefs.screen_time_range {
            ScreenTimeRange::Day => anchor < today,
            ScreenTimeRange::Week => monday_of_week(anchor) + Duration::days(6) < today,
            ScreenTimeRange::Month => (anchor.year(), anchor.month()) < (today.year(), today.month()),
            ScreenTimeRange::Year => anchor.year() < today.year(),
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
                    format!("{wd}  {}", format_duration_ms(total_ms))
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
        if matches!(range, ScreenTimeRange::Day | ScreenTimeRange::Week) {
            self.st_pending_scroll = true;
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn effective_screen_time_bucket_mins(&self) -> u16 {
        if self.prefs.st_bucket_auto {
            adaptive_bucket_mins_for_hour_height(self.prefs.hour_height)
        } else {
            normalize_bucket_mins(self.prefs.screen_time_bucket_mins)
        }
    }

    pub(crate) fn set_screen_time_bucket_auto(&mut self, cx: &mut Context<Self>) {
        self.prefs.st_bucket_auto = true;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.inspected = None;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_screen_time_bucket_mins(&mut self, mins: u16, cx: &mut Context<Self>) {
        let norm = normalize_bucket_mins(mins);
        self.prefs.st_bucket_auto = false;
        self.prefs.screen_time_bucket_mins = norm;
        self.screen_time.bucket_menu_open = false;
        self.screen_time.inspected = None;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_st_day_fold_away(&mut self, fold: bool, cx: &mut Context<Self>) {
        if self.prefs.st_day_fold_away == fold {
            return;
        }
        self.prefs.st_day_fold_away = fold;
        self.screen_time.inspected = None;
        self.st_pending_scroll = true;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_st_day_max_cols(&mut self, cols: u8, cx: &mut Context<Self>) {
        let clamped = cols.clamp(4, 8);
        if self.prefs.st_day_max_cols == clamped {
            return;
        }
        self.prefs.st_day_max_cols = clamped;
        self.screen_time.inspected = None;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn set_st_day_merge_mins(&mut self, mins: u16, cx: &mut Context<Self>) {
        if self.prefs.st_day_merge_mins == mins {
            return;
        }
        self.prefs.st_day_merge_mins = mins;
        self.screen_time.inspected = None;
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn jump_to_screen_time_day(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        self.anchor_date = day;
        self.selected_date = day;
        self.mini_month = NaiveDate::from_ymd_opt(day.year(), day.month(), 1).unwrap_or(day);
        self.screen_time.inspected = None;
        self.screen_time.bucket_menu_open = false;
        self.st_pending_scroll = true;
        if self.prefs.screen_time_range != ScreenTimeRange::Day {
            self.set_screen_time_range(ScreenTimeRange::Day, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn open_clipflow_data_folder(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.screen_time.data_dir_path().map(Path::to_path_buf) else {
            return;
        };
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(&dir).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
        }
        self.flash_hint(UiText::of(self.prefs.lang).hint_opened_data, cx);
    }

    pub(crate) fn set_screen_time_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.prefs.screen_time_enabled == enabled {
            return;
        }
        self.prefs.screen_time_enabled = enabled;
        if !enabled {
            self.screen_time.disconnect_and_clear();
            self.prefs.grid_compare_screen_time = false;
            if self.prefs.view_mode == ViewMode::ScreenTime {
                self.prefs.view_mode = ViewMode::Grid;
                self.view_mode_changed_at = Some(Instant::now());
            }
        } else {
            self.screen_time
                .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
            self.st_pending_scroll = true;
        }
        self.store.save_prefs(&self.prefs);
        cx.notify();
    }

    pub(crate) fn toggle_grid_compare_screen_time(&mut self, cx: &mut Context<Self>) {
        if self.prefs.grid_compare_screen_time {
            self.prefs.grid_compare_screen_time = false;
            self.screen_time.inspected = None;
            self.screen_time.bucket_menu_open = false;
            if self.prefs.view_mode != ViewMode::ScreenTime {
                self.screen_time.evict_inactive_caches();
            }
            self.store.save_prefs(&self.prefs);
            cx.notify();
            return;
        }
        if !self.prefs.screen_time_enabled {
            return;
        }

        if !self.screen_time.is_connected() {
            let had_error = self.screen_time.last_error().is_some();
            if !self.screen_time.is_connecting() {
                self.screen_time
                    .reconnect(self.prefs.clipflow_data_dir.as_deref(), self.prefs.lang);
            }
            if had_error {
                self.flash_hint(UiText::of(self.prefs.lang).st_no_clipflow, cx);
                cx.notify();
                return;
            }
        }
        self.prefs.grid_compare_screen_time = true;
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
        self.screen_time.inspected = Some((block.clone(), anchor));
        self.screen_time.last_inspected = Some((block, anchor));
        self.screen_time.inspected_at = Some(Instant::now());
        cx.notify();
    }

    pub(crate) fn close_screen_time_inspector(&mut self, cx: &mut Context<Self>) {
        if self.screen_time.inspected.take().is_some() {
            cx.notify();
        }
    }

    /// 一键将选中的轨迹块转为 Day0 规划日程并打开编辑浮层确认。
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
            self.mini_month =
                NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date);
            self.view_mode_changed_at = Some(Instant::now());
            if !self.prefs.grid_compare_screen_time {
                self.screen_time.evict_inactive_caches();
            }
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

    /// 可复用的 Hindsight 时间块卡片（驱动「网格对照右轨」与「屏幕时间周视图」，防 5m 模式相邻块视觉重叠）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_st_block_card(
        &self,
        block: &ScreenTimeBlock,
        next_start_min: Option<u16>,
        idx: usize,
        col_idx: usize,
        hour_h: f32,
        track_w: f32,
        ribbon_mode: bool,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interactive = !self.is_grid_morph_exiting();
        let dark = self.prefs.dark_mode;
        let start_y = (block.start_min as f32 / 60.0) * hour_h;
        let end_y = (block.end_min.max(block.start_min + 1) as f32 / 60.0) * hour_h;
        let span_px = (end_y - start_y).max(2.0);
        let gap = if span_px < 18.0 { 0.5 } else { 1.0 };
        let top = start_y + gap;
        let raw_h = (span_px - gap * 2.0).max(2.5);
        let max_non_overlap = next_start_min
            .map(|ns| {
                let next_y = (ns as f32 / 60.0) * hour_h;
                (next_y - top - if span_px < 18.0 { 0.75 } else { 1.25 }).max(2.0)
            })
            .unwrap_or(f32::INFINITY);
        let min_h = if ribbon_mode {
            6.0
        } else if raw_h >= 14.5 {
            18.0
        } else {
            raw_h.max(5.0)
        };
        let height = raw_h.max(min_h).min(max_non_overlap);
        let (bg, bg_hover, bar, border, title_fg) = st_block_colors(block.dominant_color, dark);
        let block_date = block.date;
        let day_arc = self.screen_time.day_data(block_date).cloned();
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
                .when(interactive, |el| {
                    el.hover(|s| s.bg(bar)).cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let blk = day_arc
                                .as_ref()
                                .and_then(|d| d.blocks.get(idx))
                                .or_else(|| {
                                    this.screen_time
                                        .day_data(block_date)
                                        .and_then(|d| d.blocks.get(idx))
                                })
                                .cloned();
                            if let Some(blk) = blk {
                                this.open_screen_time_inspector(blk, ev.position, cx);
                            }
                        }),
                    )
                })
                .into_any_element();
        }

        if height < 14.5 {
            return div()
                .id(id)
                .absolute()
                .top(px(top))
                .left(px(2.5))
                .right(px(2.5))
                .h(px(height))
                .rounded(px(self.prefs.card_radius((height * 0.45).clamp(2.0, 4.5))))
                .bg(bar.alpha(if dark { 0.34 } else { 0.24 }))
                .overflow_hidden()
                .when(interactive, |el| {
                    el.hover(|s| s.bg(bar.alpha(if dark { 0.50 } else { 0.38 })))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let blk = day_arc
                                    .as_ref()
                                    .and_then(|d| d.blocks.get(idx))
                                    .or_else(|| {
                                        this.screen_time
                                            .day_data(block_date)
                                            .and_then(|d| d.blocks.get(idx))
                                    })
                                    .cloned();
                                if let Some(blk) = blk {
                                    this.open_screen_time_inspector(blk, ev.position, cx);
                                }
                            }),
                        )
                })
                .when(height >= 6.0, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(px(1.5))
                            .bottom(px(1.5))
                            .left(px(2.0))
                            .w(px(2.5))
                            .rounded(px(999.0))
                            .bg(bar),
                    )
                })
                .into_any_element();
        }

        if height < 22.0 {
            return div()
                .id(id)
                .absolute()
                .top(px(top))
                .left(px(2.5))
                .right(px(2.5))
                .h(px(height))
                .rounded(px(self.prefs.card_radius(4.5)))
                .bg(bg)
                .border_1()
                .border_color(border)
                .overflow_hidden()
                .when(interactive, |el| {
                    el.hover(|s| s.bg(bg_hover)).cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let blk = day_arc
                                .as_ref()
                                .and_then(|d| d.blocks.get(idx))
                                .or_else(|| {
                                    this.screen_time
                                        .day_data(block_date)
                                        .and_then(|d| d.blocks.get(idx))
                                })
                                .cloned();
                            if let Some(blk) = blk {
                                this.open_screen_time_inspector(blk, ev.position, cx);
                            }
                        }),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .bottom(px(2.0))
                        .left(px(2.5))
                        .w(px(2.5))
                        .rounded(px(999.0))
                        .bg(bar),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h_full()
                        .items_center()
                        .pl(px(8.5))
                        .pr(px(4.0))
                        .overflow_hidden()
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(9.5))
                                .line_height(px(11.5))
                                .font_semibold()
                                .text_color(title_fg)
                                .truncate()
                                .child(block.dominant_cat_name.clone()),
                        ),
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
        let needs_icons = !block.apps.is_empty()
            && ((compact && height >= 50.0) || (!compact && max_app_rows > 0));
        let icon_cache = needs_icons.then(|| self.screen_time.image_cache_entity(cx));

        div()
            .id(id)
            .absolute()
            .top(px(top))
            .left(px(2.5))
            .right(px(2.5))
            .h(px(height))
            .rounded(px(self.prefs.card_radius(6.5)))
            .bg(bg)
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .when(interactive, |el| {
                el.hover(|s| s.bg(bg_hover)).cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let blk = day_arc
                            .as_ref()
                            .and_then(|d| d.blocks.get(idx))
                            .or_else(|| {
                                this.screen_time
                                    .day_data(block_date)
                                    .and_then(|d| d.blocks.get(idx))
                            })
                            .cloned();
                        if let Some(blk) = blk {
                            this.open_screen_time_inspector(blk, ev.position, cx);
                        }
                    }),
                )
            })
            // 左侧 2.5px 圆角分类竖条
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
                    .min_h_0()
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
                    .when(height >= 36.0, |el| {
                        el.child(
                            div()
                                .text_size(px(9.5))
                                .line_height(px(12.0))
                                .text_color(pal.text_secondary)
                                .truncate()
                                .child(time_range),
                        )
                    })
                    // 3a. 紧凑对照模式（宽屏 7 天约 96px）：底部一行 1–3 枚真实应用小图标
                    .when(compact && height >= 50.0 && !block.apps.is_empty(), |el| {
                        el.child(
                            h_flex()
                                .mt(px(2.0))
                                .items_center()
                                .gap(px(4.0))
                                .children(block.apps.iter().take(3).map(|app| {
                                    render_mini_app_icon(
                                        app.icon_path.as_ref(),
                                        app.category_color,
                                        13.5,
                                        icon_cache.as_ref(),
                                    )
                                })),
                        )
                    })
                    // 3b. 完整 Hindsight 卡片（周轨迹全宽列 / 3天对照）：图标 + 友好站点名/应用名行
                    .when(!compact && max_app_rows > 0 && !block.apps.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .mt(px(2.0))
                                .gap(px(2.0))
                                .children(block.apps.iter().take(max_app_rows).map(|app| {
                                    let label = if app.is_browser {
                                        app.domains
                                            .first()
                                            .map(|d| d.friendly_name.clone())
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
                                            icon_cache.as_ref(),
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

    /// 顶栏「屏幕时间」专属模式（日视图对齐 ClipFlow 简洁版并行泳道时间轴；周/月/年复刻 Hindsight 并统一 Day0 视觉）。
    pub(crate) fn render_screen_time_view(
        &mut self,
        avail_w: f32,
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

        if self.screen_time.is_loading() && !self.screen_time.has_wake_callback() {
            window.request_animation_frame();
        }

        if !self.screen_time.is_connected() {
            if self.screen_time.is_connecting() && self.screen_time.last_error().is_none() {
                return v_flex()
                    .flex_1()
                    .h_full()
                    .bg(pal.bg_window)
                    .items_center()
                    .justify_center()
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
                    .into_any_element();
            }

            let err_hint = self.screen_time.last_error().map(ToString::to_string);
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
                .when_some(err_hint, |el, msg| {
                    el.child(
                        div()
                            .max_w(px(360.0))
                            .text_xs()
                            .text_color(pal.text_muted)
                            .truncate()
                            .child(msg),
                    )
                })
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
                            this.st_pending_scroll = true;
                            cx.notify();
                        }))
                        .child(txt.st_redetect),
                )
                .into_any_element();
        }

        let cache = self.screen_time.image_cache_entity(cx);
        let content = match self.prefs.screen_time_range {
            ScreenTimeRange::Day => {
                self.render_st_day_lanes(avail_w, reveal_op, pal, window, cx)
            }
            ScreenTimeRange::Week => {
                self.render_st_week_timeline(avail_w, reveal_op, pal, window, cx)
            }
            ScreenTimeRange::Month => self.render_st_month(reveal_op, pal, window, cx),
            ScreenTimeRange::Year => self.render_st_year(avail_w, reveal_op, pal, window, cx),
        };
        image_cache(cache)
            .flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .child(content)
            .into_any_element()
    }

    /// 屏幕时间「日视图」：参考 ClipFlow 简洁版并行泳道时间轴（多主题泳道列、离开空白折叠、合并间隔、清洗后真实活动标题、连通竖线），
    /// 并 100% 融入 Day0 视觉语言（同一字体层级、胶囊分段控件、Ctrl+滚轮平滑密度缩放、红线与磨砂详卡）。
    fn render_st_day_lanes(
        &mut self,
        avail_w: f32,
        reveal_op: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let day = self.anchor_date;
        let is_today = day == self.today;
        let fold_away = self.prefs.st_day_fold_away;
        let max_cols_pref = self.prefs.st_day_max_cols.clamp(4, 8);
        let merge_mins = self.prefs.st_day_merge_mins;

        let day_arc = self.screen_time.day_data(day).cloned();
        let latest_active = self.screen_time.latest_active_date();

        // 复用平滑密度弹簧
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
                let cur = self.st_scroll.offset();
                let scroll_top = (-f32::from(cur.y)).max(0.0);
                let anchor_y = self
                    .zoom_anchor_y
                    .unwrap_or_else(|| (scroll_top / 160.0).clamp(0.0, 1.0) * (vp_h * 0.42));
                let ratio = hour_h / prev_h;
                let next_top = ((scroll_top + anchor_y) * ratio - anchor_y).max(0.0);
                if (next_top - scroll_top).abs() > 0.1 {
                    self.st_scroll.set_offset(point(cur.x, px(-next_top)));
                }
            }
        }
        if !density_animating {
            self.zoom_anchor_y = None;
        }
        self.rendered_hour_h = hour_h;

        let (nav_x, nav_op) = self.evaluate_nav_slide(reduce, window);
        let show_control_labels = avail_w >= 680.0;

        let fold_idx = if fold_away { 0.0_f32 } else { 1.0_f32 };
        let fold_slide = if reduce {
            fold_idx
        } else {
            spring("day0-st-fold-slide", fold_idx, SPRING_CONTROL, window, cx)
        };
        let fold_slot_w = if lang == AppLang::Ja { 78.0_f32 } else { 68.0_f32 };

        let cols_idx = DAY_COL_OPTIONS
            .iter()
            .position(|&n| n == max_cols_pref)
            .unwrap_or(0) as f32;
        let cols_max_idx = DAY_COL_OPTIONS.len().saturating_sub(1) as f32;
        let cols_slide = if reduce {
            cols_idx
        } else {
            spring("day0-st-cols-slide", cols_idx, SPRING_CONTROL, window, cx)
        };
        let cols_slot_w = 26.0_f32;

        let merge_idx = MERGE_GAP_OPTIONS
            .iter()
            .position(|&m| m == merge_mins)
            .unwrap_or(0) as f32;
        let merge_max_idx = MERGE_GAP_OPTIONS.len().saturating_sub(1) as f32;
        let merge_slide = if reduce {
            merge_idx
        } else {
            spring("day0-st-merge-slide", merge_idx, SPRING_CONTROL, window, cx)
        };
        let merge_slot_w = if lang == AppLang::Ja { 38.0_f32 } else { 34.0_f32 };

        // 1. 顶部极简控制条：[ 折叠离开 | 全天 ]   列数 [ 4 | 6 | 8 ]   合并 [ 关 | 2m | 5m | 15m ]
        let control_strip = h_flex()
            .w_full()
            .h(px(38.0))
            .px_4()
            .items_center()
            .justify_between()
            .gap_3()
            .border_b_1()
            .border_color(pal.grid_line)
            .bg(pal.bg_window)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .h(px(26.0))
                            .p(px(2.0))
                            .rounded(px(999.0))
                            .bg(pal.bg_pill)
                            .border_1()
                            .border_color(pal.border)
                            .child(
                                h_flex()
                                    .relative()
                                    .w(px(fold_slot_w * 2.0))
                                    .h_full()
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(0.0))
                                            .left(px(fold_slide.clamp(0.0, 1.0) * fold_slot_w))
                                            .w(px(fold_slot_w))
                                            .h_full()
                                            .rounded(px(999.0))
                                            .bg(pal.bg_pill_active)
                                            .shadow_xs(),
                                    )
                                    .children(
                                        [(true, txt.st_fold_away), (false, txt.st_full_day)]
                                            .into_iter()
                                            .enumerate()
                                            .map(|(i, (val, lbl))| {
                                                let active = fold_away == val;
                                                div()
                                                    .id(("st-day-fold", i))
                                                    .relative()
                                                    .h_full()
                                                    .w(px(fold_slot_w))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .bg(gpui::transparent_black())
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(if active {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_st_day_fold_away(val, cx);
                                                    }))
                                                    .child(lbl)
                                            }),
                                    ),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    // 列数 4 | 6 | 8
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .when(show_control_labels, |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.text_muted)
                                        .child(txt.st_cols),
                                )
                            })
                            .child(
                                div()
                                    .h(px(26.0))
                                    .p(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(pal.bg_pill)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        h_flex()
                                            .relative()
                                            .w(px(cols_slot_w * DAY_COL_OPTIONS.len() as f32))
                                            .h_full()
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(0.0))
                                                    .left(px(
                                                        cols_slide.clamp(0.0, cols_max_idx)
                                                            * cols_slot_w,
                                                    ))
                                                    .w(px(cols_slot_w))
                                                    .h_full()
                                                    .rounded(px(999.0))
                                                    .bg(pal.bg_pill_active)
                                                    .shadow_xs(),
                                            )
                                            .children(DAY_COL_OPTIONS.into_iter().map(|n| {
                                                let active = max_cols_pref == n;
                                                div()
                                                    .id(("st-day-cols", n as usize))
                                                    .relative()
                                                    .h_full()
                                                    .w(px(cols_slot_w))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .bg(gpui::transparent_black())
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(if active {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_st_day_max_cols(n, cx);
                                                    }))
                                                    .child(format!("{n}"))
                                            })),
                                    ),
                            ),
                    )
                    // 合并 关 | 2m | 5m | 15m
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .when(show_control_labels, |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(pal.text_muted)
                                        .child(txt.st_merge),
                                )
                            })
                            .child(
                                div()
                                    .h(px(26.0))
                                    .p(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(pal.bg_pill)
                                    .border_1()
                                    .border_color(pal.border)
                                    .child(
                                        h_flex()
                                            .relative()
                                            .w(px(merge_slot_w * MERGE_GAP_OPTIONS.len() as f32))
                                            .h_full()
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(0.0))
                                                    .left(px(
                                                        merge_slide.clamp(0.0, merge_max_idx)
                                                            * merge_slot_w,
                                                    ))
                                                    .w(px(merge_slot_w))
                                                    .h_full()
                                                    .rounded(px(999.0))
                                                    .bg(pal.bg_pill_active)
                                                    .shadow_xs(),
                                            )
                                            .children(MERGE_GAP_OPTIONS.into_iter().map(|m| {
                                                let active = merge_mins == m;
                                                let lbl = if m == 0 {
                                                    txt.off.to_string()
                                                } else {
                                                    format!("{m}m")
                                                };
                                                div()
                                                    .id(("st-day-merge", m as usize))
                                                    .relative()
                                                    .h_full()
                                                    .w(px(merge_slot_w))
                                                    .rounded(px(999.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .bg(gpui::transparent_black())
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(if active {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_st_day_merge_mins(m, cx);
                                                    }))
                                                    .child(lbl)
                                            })),
                                    ),
                            ),
                    ),
            );

        // 异步加载中：保留 `st_pending_scroll`，避免首帧闪现「暂无记录」误导
        if day_arc.is_none() && self.screen_time.is_loading() {
            return v_flex()
                .flex_1()
                .h_full()
                .min_w_0()
                .bg(pal.bg_window)
                .opacity(reveal_op)
                .overflow_hidden()
                .on_scroll(cx.listener(Self::handle_calendar_scroll))
                .child(control_strip)
                .child(div().flex_1().w_full())
                .into_any_element();
        }

        // 当日无记录空态（附一键跳至最近有记录日期）
        let Some(day_data) = day_arc.filter(|d| d.total_active_ms > 0 && !d.threads.is_empty())
        else {
            self.st_pending_scroll = false;
            return v_flex()
                .flex_1()
                .h_full()
                .min_w_0()
                .bg(pal.bg_window)
                .opacity(reveal_op)
                .overflow_hidden()
                .on_scroll(cx.listener(Self::handle_calendar_scroll))
                .child(control_strip)
                .child(
                    v_flex()
                        .relative()
                        .left(px(nav_x))
                        .opacity(nav_op)
                        .flex_1()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            div()
                                .w(px(42.0))
                                .h(px(42.0))
                                .rounded(px(12.0))
                                .bg(pal.bg_pill)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Activity)
                                        .size(px(19.0))
                                        .text_color(pal.text_muted),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .child(txt.st_empty_day),
                        )
                        .when_some(latest_active.filter(|&d| d != day), |el, latest| {
                            el.child(
                                h_flex()
                                    .id("st-jump-latest-btn")
                                    .h(px(28.0))
                                    .px_3()
                                    .rounded(px(999.0))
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
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.jump_to_screen_time_day(latest, cx);
                                    }))
                                    .child(format!(
                                        "{} {}/{}",
                                        txt.st_jump_latest,
                                        latest.month(),
                                        latest.day()
                                    ))
                                    .child(
                                        Icon::new(IconName::ChevronRight)
                                            .size(px(12.0))
                                            .text_color(pal.today_badge_bg),
                                    ),
                            )
                        }),
                )
                .into_any_element();
        };

        // 2. 按窗口可用宽度自适应限制可见列数（保底每列 >= 118px，窄窗永不挤压变形）
        let lanes_avail_w = (avail_w - TIME_GUTTER_W).max(240.0);
        let max_fit_cols = (lanes_avail_w / 118.0).floor().clamp(2.0, 8.0) as usize;
        let visible_cap = (max_cols_pref as usize).min(max_fit_cols).max(2);
        let include_rest = day_data.threads.len() > visible_cap;
        let top_count = if include_rest {
            visible_cap - 1
        } else {
            day_data.threads.len()
        };
        let top_threads: &[DayThreadSummary] = &day_data.threads[..top_count];
        let rest_duration_ms: i64 = if include_rest {
            day_data.threads[top_count..]
                .iter()
                .map(|t| t.duration_ms)
                .sum()
        } else {
            0
        };
        let lane_blocks = self.screen_time.get_or_build_lane_blocks(
            day,
            &day_data,
            top_count,
            include_rest,
            merge_mins,
            lang,
        );

        // 3. 构建时间轴坐标映射器（折叠模式下自动裁剪首条活跃前空白与 >=25m 离开段）
        let first_m = day_data.first_active_min.unwrap_or(0) as f32;
        let last_m = day_data.last_active_min.unwrap_or(1440) as f32;
        let win_start_min = if fold_away {
            (((first_m - 15.0).max(0.0) / 30.0).floor() * 30.0).max(0.0)
        } else {
            0.0
        };
        let mut raw_end = (last_m + 15.0).min(1440.0);
        if is_today {
            raw_end = raw_end.max((self.now_mins as f32 + 15.0).min(1440.0));
        }
        let win_end_min = if fold_away {
            ((raw_end / 30.0).ceil() * 30.0)
                .clamp((win_start_min + 60.0).min(1440.0), 1440.0)
        } else {
            1440.0
        };
        // 折叠离开模式下活跃时段总跨度仅 3–8h，自动放大 2.6×（默认 ~161px/h，约 2.7px/min），
        // 让 7–15 分钟活动块也清晰展示完整标题（1:1 对齐简洁版「小时」缩放可读性），同时 Ctrl+滚轮无缝联动
        let lane_hour_h = if fold_away { hour_h * 2.6 } else { hour_h };
        let mapper = LaneTimeMapper::build(
            win_start_min,
            win_end_min,
            &day_data.away_gaps,
            lane_hour_h,
            fold_away,
        );

        // 首次进入 / 切换历史日期 / 切换全天时自动定位到当日活跃首段（彻底根治 00:00 空白页）
        if self.st_pending_scroll {
            self.st_pending_scroll = false;
            if fold_away {
                self.st_scroll.set_offset(point(px(0.0), px(0.0)));
            } else {
                let target_y = ((first_m / 60.0) - 0.6).max(0.0) * lane_hour_h;
                self.st_scroll.set_offset(point(px(0.0), px(-target_y)));
            }
        }

        let now_y = mapper.y_of(self.now_mins as f32);
        let first_hour = ((win_start_min / 60.0).ceil() as u32).min(23);
        let last_hour = ((win_end_min / 60.0).floor() as u32).min(23);
        let visible_hours: Vec<u32> = (first_hour..=last_hour)
            .filter(|&h| !mapper.is_inside_folded_band((h * 60) as f32))
            .collect();

        // 4. 固定列头（图标 + 主题名 + 累计时长）
        let mut header_cells: Vec<AnyElement> = Vec::with_capacity(lane_blocks.len());
        for (idx, t) in top_threads.iter().enumerate() {
            let accent_hex = thread_accent_hex(t.color_index, dark);
            header_cells.push(
                v_flex()
                    .id(("st-lane-hdr", idx))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .items_center()
                    .justify_center()
                    .gap(px(2.5))
                    .child(render_lane_header_icon(
                        t.icon_path.as_ref(),
                        &t.name,
                        accent_hex,
                        false,
                        dark,
                    ))
                    .child(
                        div()
                            .max_w_full()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_primary)
                            .truncate()
                            .child(t.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child(format_duration_ms(t.duration_ms)),
                    )
                    .into_any_element(),
            );
        }
        if include_rest {
            header_cells.push(
                v_flex()
                    .id(("st-lane-hdr", top_threads.len()))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .items_center()
                    .justify_center()
                    .gap(px(2.5))
                    .child(render_lane_header_icon(
                        None,
                        txt.st_other,
                        if dark { 0x64748B } else { 0x6B7280 },
                        true,
                        dark,
                    ))
                    .child(
                        div()
                            .max_w_full()
                            .text_xs()
                            .font_semibold()
                            .text_color(pal.text_secondary)
                            .truncate()
                            .child(txt.st_other),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child(format_duration_ms(rest_duration_ms)),
                    )
                    .into_any_element(),
            );
        }

        // 5. 构建左侧时间刻度槽
        let gutter = div()
            .relative()
            .w(px(TIME_GUTTER_W))
            .h_full()
            .flex_shrink_0()
            .children(visible_hours.iter().map(|&h| {
                let y = mapper.y_of((h * 60) as f32);
                let now_prox = if is_today {
                    (((y - now_y).abs() - 9.0) / 12.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                div()
                    .absolute()
                    .top(px((y - 7.0).max(0.0)))
                    .right(px(8.0))
                    .opacity(now_prox)
                    .text_size(px(10.5))
                    .text_color(pal.text_muted)
                    .child(format!("{h:02}:00"))
            }))
            .when(is_today, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px((now_y - 10.0).max(0.0)))
                        .left(px(4.0))
                        .right(px(4.0))
                        .h(px(20.0))
                        .rounded(px(999.0))
                        .bg(pal.now_red)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_bold()
                        .text_color(gpui::white())
                        .child(format_minutes(self.now_mins)),
                )
            });

        // 6. 构建每条主题泳道列（竖向连通线 + 实色圆角活动块）
        let mut lane_columns: Vec<AnyElement> = Vec::with_capacity(lane_blocks.len());
        for (col_idx, blocks) in lane_blocks.iter().enumerate() {
            let is_rest_col = include_rest && col_idx == top_threads.len();
            let col_accent: Hsla = if is_rest_col {
                if dark {
                    rgb(0x4E5566).into()
                } else {
                    rgb(0xB8BDC7).into()
                }
            } else {
                rgb(thread_accent_hex(top_threads[col_idx].color_index, dark)).into()
            };

            // 预投影本列所有块的 (y0, y1) 并做相邻防重叠保护
            let mut geom: Vec<(f32, f32)> = blocks
                .iter()
                .map(|b| (mapper.y_of(b.start_min_f), mapper.y_of(b.end_min_f)))
                .collect();
            for i in 0..geom.len() {
                let next_y0 = geom.get(i + 1).map(|g| g.0);
                let mut h = (geom[i].1 - geom[i].0).max(6.0);
                if let Some(ny0) = next_y0 {
                    let cap = (ny0 - geom[i].0 - 2.0).max(4.5);
                    if h > cap {
                        h = cap;
                    }
                }
                geom[i].1 = geom[i].0 + h;
            }

            // 同列连续块之间的优雅竖向导引线（不跨折叠离开段、且间隔 <= 60m）
            let mut connectors: Vec<AnyElement> = Vec::new();
            if !is_rest_col {
                for i in 0..blocks.len().saturating_sub(1) {
                    let gap_m = blocks[i + 1].start_min_f - blocks[i].end_min_f;
                    if gap_m <= 60.0
                        && !mapper.crosses_band(blocks[i].end_min_f, blocks[i + 1].start_min_f)
                    {
                        let cy0 = geom[i].1;
                        let cy1 = geom[i + 1].0;
                        if cy1 > cy0 + 1.0 {
                            connectors.push(
                                div()
                                    .absolute()
                                    .top(px(cy0))
                                    .left(relative(0.5))
                                    .ml(px(-1.0))
                                    .w(px(2.0))
                                    .h(px(cy1 - cy0))
                                    .bg(col_accent.alpha(if dark { 0.30 } else { 0.24 }))
                                    .into_any_element(),
                            );
                        }
                    }
                }
            }

            // 泳道活动色块（零帧级 `ScreenTimeBlock` 构建，点击时才按索引懒构造）
            let mut cards: Vec<AnyElement> = Vec::with_capacity(blocks.len());
            for (b_idx, blk) in blocks.iter().enumerate() {
                let (y0, y1) = geom[b_idx];
                let h = (y1 - y0).max(4.5);
                let radius = if h >= 18.0 { 7.5 } else if h >= 10.0 { 5.0 } else { 3.5 };
                let fill = if blk.is_rest {
                    col_accent.alpha(if dark { 0.78 } else { 0.76 })
                } else {
                    col_accent
                };
                let fill_hover = if blk.is_rest {
                    col_accent.alpha(0.95)
                } else {
                    col_accent.alpha(0.88)
                };
                let label_text = if h >= 17.0 {
                    if blk.is_rest {
                        if !blk.title.is_empty() && blk.title != blk.thread_name {
                            format!("{} · {}", blk.thread_name, blk.title)
                        } else {
                            blk.thread_name.clone()
                        }
                    } else if !blk.title.is_empty() {
                        blk.title.clone()
                    } else {
                        blk.thread_name.clone()
                    }
                } else {
                    String::new()
                };
                let lane_blocks_for_click = Arc::clone(&lane_blocks);
                let show_multiline = h >= 42.0;

                cards.push(
                    div()
                        .id(("st-lane-blk", col_idx * 2000 + b_idx))
                        .absolute()
                        .top(px(y0))
                        .left(px(8.0))
                        .right(px(8.0))
                        .h(px(h))
                        .rounded(px(self.prefs.card_radius(radius)))
                        .bg(fill)
                        .hover(move |s| s.bg(fill_hover))
                        .cursor_pointer()
                        .overflow_hidden()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(clicked_blk) = lane_blocks_for_click
                                    .get(col_idx)
                                    .and_then(|c| c.get(b_idx))
                                {
                                    this.open_screen_time_inspector(
                                        merged_lane_to_inspector_block(clicked_blk),
                                        ev.position,
                                        cx,
                                    );
                                }
                            }),
                        )
                        .when(h >= 17.0, |el| {
                            el.px(px(8.5))
                                .py(px(if h < 26.0 { 1.5 } else { 5.0 }))
                                .child(
                                    div()
                                        .w_full()
                                        .text_size(px(if h < 24.0 { 10.5 } else { 11.5 }))
                                        .line_height(px(if h < 24.0 { 13.5 } else { 15.5 }))
                                        .font_medium()
                                        .text_color(gpui::white().alpha(0.96))
                                        .when(!show_multiline, |t| t.truncate())
                                        .child(label_text),
                                )
                        })
                        .into_any_element(),
                );
            }

            lane_columns.push(
                div()
                    .id(("st-lane-col", col_idx))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when(col_idx > 0, |el| {
                        el.border_l_1().border_color(pal.grid_line.alpha(0.65))
                    })
                    .children(connectors)
                    .children(cards)
                    .into_any_element(),
            );
        }

        // 7. 折叠离开横带（铺在泳道分隔线之上，形成清晰中断感，对齐简洁版 `离开 12h 02m`）
        let away_bands: Vec<AnyElement> = mapper
            .bands
            .iter()
            .enumerate()
            .map(|(idx, band)| {
                let label = format!("{} {}", txt.st_away_prefix, format_duration_ms(band.duration_ms));
                h_flex()
                    .id(("st-away-band", idx))
                    .absolute()
                    .top(px(band.y_top + 2.0))
                    .left(px(4.0))
                    .right(px(8.0))
                    .h(px(AWAY_BAND_H - 4.0))
                    .px_3()
                    .rounded(px(8.0))
                    .bg(if dark {
                        rgb(0x232630)
                    } else {
                        rgb(0xF1F2F6)
                    })
                    .border_1()
                    .border_color(pal.grid_line.alpha(0.9))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_medium()
                            .text_color(pal.text_muted)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(pal.text_muted.alpha(0.75))
                            .child(format!(
                                "{}–{}",
                                format_minutes(band.start_min.round() as u16),
                                format_minutes(band.end_min.round() as u16),
                            )),
                    )
                    .into_any_element()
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
            .child(control_strip)
            // 固定主题泳道列头
            .child(
                h_flex()
                    .w_full()
                    .h(px(66.0))
                    .items_center()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .bg(pal.bg_window)
                    .child(div().w(px(TIME_GUTTER_W)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .relative()
                                    .left(px(nav_x))
                                    .opacity(nav_op)
                                    .w_full()
                                    .h_full()
                                    .children(header_cells),
                            ),
                    ),
            )
            // 可滚动并行泳道画布（规范 `.overflow_y_scroll().track_scroll(&self.st_scroll)` + 父级 `.vertical_scrollbar(&self.st_scroll)`）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(self.grid_viewport_bounds.overlay())
                    .child(
                        div()
                            .id("st-day-lanes-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.st_scroll)
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(mapper.total_h))
                                    .flex()
                                    .on_scroll(cx.listener(Self::handle_calendar_scroll))
                                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
                                    .child(gutter)
                                    .child(
                                        div()
                                            .relative()
                                            .left(px(nav_x))
                                            .opacity(nav_op)
                                            .flex_1()
                                            .h_full()
                                            .min_w_0()
                                            .flex()
                                            // 水平整点辅助线
                                            .children(visible_hours.iter().map(|&h| {
                                                let y = mapper.y_of((h * 60) as f32);
                                                div()
                                                    .absolute()
                                                    .top(px(y))
                                                    .left_0()
                                                    .right_0()
                                                    .h(px(1.0))
                                                    .bg(pal.grid_line.alpha(0.75))
                                            }))
                                            // 并行主题泳道列
                                            .children(lane_columns)
                                            // 折叠离开空白横带
                                            .children(away_bands)
                                            // 今日未来时段轻柔遮罩 + 置顶鲜红当前时刻线
                                            .when(is_today, |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .top(px(now_y))
                                                        .left_0()
                                                        .right_0()
                                                        .bottom_0()
                                                        .bg(pal
                                                            .bg_sidebar
                                                            .alpha(if dark { 0.22 } else { 0.30 })),
                                                )
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top(px(now_y - 1.0))
                                                        .left_0()
                                                        .right_0()
                                                        .h(px(2.0))
                                                        .bg(pal.now_red),
                                                )
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top(px(now_y - 3.5))
                                                        .left(px(-3.5))
                                                        .w(px(7.0))
                                                        .h(px(7.0))
                                                        .rounded(px(999.0))
                                                        .bg(pal.now_red),
                                                )
                                            }),
                                    ),
                            ),
                    )
                    .vertical_scrollbar(&self.st_scroll),
            )
            .into_any_element()
    }

    /// 屏幕时间「周视图」：100% 复用 Day0 统一时间轴视觉（同一时间槽、红线红胶囊、列头样式与 Ctrl+滚轮密度弹簧）。
    fn render_st_week_timeline(
        &mut self,
        avail_w: f32,
        reveal_op: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let lang = self.prefs.lang;
        let start = monday_of_week(self.anchor_date);
        let days: Vec<NaiveDate> = (0..7).map(|i| start + Duration::days(i)).collect();
        let show_now = days.contains(&self.today);

        // 复用主网格同一套平滑密度弹簧与指针锚定滚动（作用于独立的 `self.st_scroll`）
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
                let cur = self.st_scroll.offset();
                let scroll_top = (-f32::from(cur.y)).max(0.0);
                let anchor_y = self
                    .zoom_anchor_y
                    .unwrap_or_else(|| (scroll_top / 160.0).clamp(0.0, 1.0) * (vp_h * 0.42));
                let anchor_hour = (scroll_top + anchor_y) / prev_h;
                let max_scroll = (hour_h * 24.0 - vp_h).max(0.0);
                let next_top = (anchor_hour * hour_h - anchor_y).clamp(0.0, max_scroll);
                if (next_top - scroll_top).abs() > 0.1 {
                    self.st_scroll.set_offset(point(cur.x, px(-next_top)));
                }
            }
        }
        if !density_animating {
            self.zoom_anchor_y = None;
        }
        self.rendered_hour_h = hour_h;

        let total_grid_h = hour_h * 24.0;
        let now_top = (self.now_mins as f32 / 60.0) * hour_h;
        let content_w = (avail_w - TIME_GUTTER_W).max(320.0);
        let col_w = content_w / 7.0;
        let pan_px = self.evaluate_pan_offset(reduce, window);

        // 零深拷贝读取每周 7 天 `Arc<ScreenTimeDayData>`
        let per_day: Vec<(NaiveDate, Option<Arc<ScreenTimeDayData>>)> = days
            .iter()
            .map(|&d| (d, self.screen_time.day_data(d).cloned()))
            .collect();

        // 切换周或切入周视图时自动滚到本周最早活跃时段（异步加载期间保留挂起滚动，历史周永不停留在 00:00 空白）
        let all_days_loaded = per_day.iter().all(|(_, dd)| dd.is_some());
        if self.st_pending_scroll && (all_days_loaded || !self.screen_time.is_loading()) {
            self.st_pending_scroll = false;
            let earliest = per_day
                .iter()
                .filter_map(|(_, dd)| dd.as_ref().and_then(|d| d.first_active_min))
                .min();
            let target_hour = match earliest {
                Some(m) => ((m as f32 / 60.0) - 0.6).max(0.0),
                None if show_now => ((self.now_mins as f32 / 60.0) - 2.0).max(0.0),
                None => 8.0,
            };
            self.st_scroll
                .set_offset(point(px(0.0), px(-(target_hour * hour_h))));
        }

        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let header_h = 48.0_f32;
        let glass_tokens = is_glass.then(|| pal.glass(dark));
        let header_glass: Option<AnyElement> = if let Some(g) = glass_tokens {
            let vp_bounds = self.grid_viewport_bounds.get();
            let vp_w = f32::from(vp_bounds.size.width);
            let vp_h_raw = f32::from(vp_bounds.size.height);
            let (vp_origin_x, vp_origin_y, vp_h) = if vp_w > 1.0 && vp_h_raw > 1.0 {
                (
                    f32::from(vp_bounds.origin.x),
                    f32::from(vp_bounds.origin.y),
                    vp_h_raw,
                )
            } else {
                let fallback_y = 34.0 + 58.0 + header_h;
                (
                    0.0,
                    fallback_y,
                    (f32::from(window.viewport_size().height) - fallback_y).max(200.0),
                )
            };
            let scroll_y = f32::from(self.st_scroll.offset().y);
            let vis_top = vp_origin_y - header_h - 96.0;
            let vis_bot = vp_origin_y + vp_h + 40.0;

            let mut blobs = self.glass_blobs.borrow_mut();
            blobs.clear();
            for (col_idx, (_, dd)) in per_day.iter().enumerate() {
                if let Some(day_data) = dd.as_deref() {
                    let col_x = vp_origin_x + TIME_GUTTER_W + col_idx as f32 * col_w + pan_px;
                    for blk in &day_data.blocks {
                        let start_y = (blk.start_min as f32 / 60.0) * hour_h;
                        let end_y = (blk.end_min.max(blk.start_min + 1) as f32 / 60.0) * hour_h;
                        let blk_h = (end_y - start_y).max(4.0);
                        let card_y = vp_origin_y + start_y + scroll_y;
                        if card_y + blk_h < vis_top || card_y > vis_bot {
                            continue;
                        }
                        blobs.push(GlassColorBlob {
                            x: col_x,
                            y: card_y,
                            w: col_w,
                            h: blk_h,
                            color: rgb(blk.dominant_color).into(),
                        });
                    }
                }
            }
            Some(render_progressive_header_glass(
                vp_origin_x,
                vp_origin_y - header_h,
                avail_w,
                header_h,
                &blobs,
                &g,
                dark,
                reduce,
            ))
        } else {
            if !self.glass_blobs.borrow().is_empty() {
                self.glass_blobs.borrow_mut().clear();
            }
            None
        };

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(pal.bg_window)
            .opacity(reveal_op)
            .on_scroll(cx.listener(Self::handle_calendar_scroll))
            .on_pinch(cx.listener(Self::handle_calendar_pinch))
            // 1. 统一 Day0 风格日期列头 + 每日活跃总时长副行（点击钻入简洁版日视图）
            .child(
                h_flex()
                    .relative()
                    .w_full()
                    .h(px(header_h))
                    .items_center()
                    .border_b_1()
                    .border_color(if is_glass {
                        gpui::transparent_black()
                    } else {
                        pal.grid_line
                    })
                    .when_some(header_glass, |el, gl| el.child(gl))
                    .child(div().w(px(TIME_GUTTER_W)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .relative()
                                    .left(px(pan_px))
                                    .w_full()
                                    .h_full()
                                    .children(per_day.iter().enumerate().map(|(idx, (day, dd))| {
                                        let day = *day;
                                        let is_today = day == self.today;
                                        let is_future = day > self.today;
                                        let is_selected = day == self.selected_date && !is_today;
                                        let total_ms =
                                            dd.as_ref().map(|d| d.total_active_ms).unwrap_or(0);
                                        let dur_str = if total_ms > 0 {
                                            format_duration_ms(total_ms)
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
                                            .cursor(CursorStyle::OpenHand)
                                            .when(is_future, |el| el.opacity(0.45))
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.start_day_header_pan(
                                                            day, col_w, true, ev, cx,
                                                        );
                                                    },
                                                ),
                                            )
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
                    ),
            )
            // 2. 可滚动 24 小时周时间轴（修复 ScrollHandle + 规范 `.vertical_scrollbar(&self.st_scroll)`）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(pal.bg_window)
                    .child(self.grid_viewport_bounds.overlay())
                    .child(
                        div()
                            .id("st-week-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.st_scroll)
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(total_grid_h))
                                    .flex()
                                    .on_scroll(cx.listener(Self::handle_calendar_scroll))
                                    .on_pinch(cx.listener(Self::handle_calendar_pinch))
                                    .child(self.render_time_gutter(
                                        24,
                                        hour_h,
                                        now_top,
                                        None,
                                        show_now,
                                        pal,
                                    ))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .h_full()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(paint_st_week_hour_lines(hour_h, pal.grid_line))
                                            .child(
                                                div()
                                                    .relative()
                                                    .left(px(pan_px))
                                                    .w_full()
                                                    .h_full()
                                                    .flex()
                                                    .children(per_day.into_iter().enumerate().map(
                                                |(col_idx, (day, dd))| {
                                                    let is_today = day == self.today;
                                                    let is_future = day > self.today;
                                                    let blocks_slice: &[ScreenTimeBlock] = dd
                                                        .as_deref()
                                                        .map(|d| d.blocks.as_slice())
                                                        .unwrap_or(&[]);
                                                    let cards: Vec<AnyElement> = blocks_slice
                                                        .iter()
                                                        .enumerate()
                                                        .map(|(b_idx, blk)| {
                                                            let next_s = blocks_slice
                                                                .get(b_idx + 1)
                                                                .map(|n| n.start_min);
                                                            self.render_st_block_card(
                                                                blk, next_s, b_idx, col_idx,
                                                                hour_h, col_w, false, pal, cx,
                                                            )
                                                        })
                                                        .collect();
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
                                                        .when(is_future, |el| {
                                                            el.bg(pal.bg_sidebar.alpha(if dark {
                                                                0.22
                                                            } else {
                                                                0.34
                                                            }))
                                                        })
                                                        .children(cards)
                                                        // 今日未来时段轻罩 + 红线绘制在卡片之上确保永不被遮挡
                                                        .when(is_today, |el| {
                                                            el.child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(now_top))
                                                                    .left_0()
                                                                    .right_0()
                                                                    .bottom_0()
                                                                    .bg(pal.bg_sidebar.alpha(
                                                                        if dark { 0.18 } else { 0.25 },
                                                                    )),
                                                            )
                                                            .child(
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
                                                },
                                            )),
                                            ),
                                    ),
                            ),
                    )
                    .vertical_scrollbar(&self.st_scroll),
            )
            .into_any_element()
    }

    /// 屏幕时间「月视图」：Hindsight 风格月历总览（自适应行高防裁切、Top 2–4 分类竖色条、格底分段占比条、点日钻入简洁版日视图）。
    fn render_st_month(
        &mut self,
        reveal_op: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (nav_x, nav_op) = self.evaluate_nav_slide(cx.reduce_motion(), window);
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let year = self.anchor_date.year();
        let month = self.anchor_date.month();
        let today = self.today;
        let selected_date = self.selected_date;
        let (start, end, grid_days) = month_grid_days(year, month);
        if !self.screen_time.has_summaries_for(start, end, lang) {
            self.screen_time.ensure_summaries_range(
                start,
                end,
                lang,
                self.prefs.clipflow_data_dir.as_deref(),
            );
        }

        let weeks_count = grid_days.len() / 7;
        let vp_h = f32::from(window.viewport_size().height).max(480.0);
        let est_cell_h = (vp_h - 140.0) / weeks_count.max(1) as f32;
        let max_cats = if est_cell_h >= 122.0 {
            4usize
        } else if est_cell_h >= 100.0 {
            3
        } else {
            2
        };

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
            // 月历网格（等高 5 或 6 行铺满视口，翻月平滑滑入；零日汇总与分类 Vec 克隆）
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .relative()
                            .left(px(nav_x))
                            .opacity(nav_op)
                            .w_full()
                            .h_full()
                            .children((0..weeks_count).map(|r_idx| {
                                let row_days = &grid_days[r_idx * 7..(r_idx + 1) * 7];
                                h_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .when(r_idx > 0, |el| el.border_t_1().border_color(pal.grid_line))
                                    .children(row_days.iter().copied().enumerate().map(|(c_idx, day)| {
                                        let sum = self.screen_time.day_summary(day);
                                        let in_month = day.month() == month;
                                        let is_today = day == today;
                                        let is_future = day > today;
                                        let is_selected = day == selected_date && !is_today;
                                        let day_label = if day.day() == 1 {
                                            format!("{} {}", month_label(day.month(), lang), day.day())
                                        } else {
                                            format!("{}", day.day())
                                        };
                                        let all_cats: &[CategoryShare] = sum
                                            .map(|s| s.categories.as_slice())
                                            .unwrap_or(&[]);
                                        let total_ms = sum.map(|s| s.total_active_ms).unwrap_or(0);

                                        v_flex()
                                            .id(("st-month-cell", r_idx * 7 + c_idx))
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .overflow_hidden()
                                            .px_2()
                                            .py_1p5()
                                            .justify_between()
                                            .when(c_idx > 0, |el| {
                                                el.border_l_1().border_color(pal.grid_line)
                                            })
                                            .when(is_future, |el| el.opacity(0.32))
                                            .when(!is_future && !in_month, |el| el.opacity(0.46))
                                            .when(!is_future, |el| {
                                                el.hover(|s| s.bg(pal.bg_hover))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.jump_to_screen_time_day(day, cx);
                                                    }))
                                            })
                                            .child(
                                                v_flex()
                                                    .w_full()
                                                    .min_h_0()
                                                    .overflow_hidden()
                                                    .gap(px(2.5))
                                                    // 右上角日期号（今日珊瑚橙圆标 / 选中柔灰环）
                                                    .child(
                                                        h_flex().w_full().justify_end().child(
                                                            div()
                                                                .min_w(px(21.0))
                                                                .h(px(21.0))
                                                                .px(px(if day.day() == 1 { 5.0 } else { 0.0 }))
                                                                .rounded(px(999.0))
                                                                .bg(if is_today {
                                                                    pal.today_badge_bg
                                                                } else if is_selected {
                                                                    pal.bg_pill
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
                                                    // 自适应 Top N 分类行（左侧 2.5px 竖色条 + 分类名 + 右对齐耗时）
                                                    .child(
                                                        v_flex()
                                                            .w_full()
                                                            .gap(px(2.0))
                                                            .children(all_cats.iter().take(max_cats).map(|cat| {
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
                                                                                    .child(cat.name.clone()),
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
                                            // 格底分段彩色占比胶囊条
                                            .child(render_category_proportion_bar(
                                                all_cats, total_ms, 4.0, pal,
                                            ))
                                    }))
                            })),
                    ),
            )
            .into_any_element()
    }

    /// 屏幕时间「年视图」：响应式 2–4 列十二月热力卡（12 块月度 Canvas 直接绘制 + 缓存预聚合 + WCAG 高对比数字 + 悬停反馈）。
    fn render_st_year(
        &mut self,
        avail_w: f32,
        reveal_op: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (nav_x, nav_op) = self.evaluate_nav_slide(cx.reduce_motion(), window);
        let lang = self.prefs.lang;
        let dark = self.prefs.dark_mode;
        let year = self.anchor_date.year();
        let today = self.today;
        let months = self.screen_time.ensure_year_cards(
            year,
            lang,
            self.prefs.clipflow_data_dir.as_deref(),
        );

        let col_count = ((avail_w - 48.0) / 256.0).floor().clamp(2.0, 4.0) as usize;
        let row_count = (12 + col_count - 1) / col_count;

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
                    .relative()
                    .left(px(nav_x))
                    .opacity(nav_op)
                    .w_full()
                    .max_w(px(1180.0))
                    .mx_auto()
                    .px_6()
                    .py_5()
                    .gap_4()
                    .children((0..row_count).map(|row_i| {
                        h_flex()
                            .w_full()
                            .gap_4()
                            .children((0..col_count).map(|col_i| {
                                let m_idx = row_i * col_count + col_i;
                                if m_idx >= months.len() {
                                    return div().flex_1().min_w_0().into_any_element();
                                }
                                let mc = &months[m_idx];
                                let m_num = mc.month;
                                let leading_blanks = mc.leading_blanks;
                                let days_in_month = mc.days_in_month as usize;
                                let first_day = NaiveDate::from_ymd_opt(year, m_num, 1).unwrap();
                                let dur_str = if mc.total_ms > 0 {
                                    format_duration_ms(mc.total_ms)
                                } else {
                                    "—".to_string()
                                };

                                // 单月 6×7 热力格 Canvas + prepaint 坐标采集（零日格 div、零 format! 分配）
                                let grid_bounds: Rc<Cell<Bounds<Pixels>>> =
                                    Rc::new(Cell::new(Bounds::default()));
                                let prepaint_bounds = Rc::clone(&grid_bounds);
                                let move_bounds = Rc::clone(&grid_bounds);
                                let click_bounds = Rc::clone(&grid_bounds);
                                let months_for_paint = Rc::clone(&months);
                                let empty_fill = pal.bg_pill.alpha(if dark { 0.55 } else { 0.72 });
                                let future_fg = pal.text_muted.alpha(0.42);
                                let empty_fg = pal.text_muted.alpha(0.75);
                                let today_border = pal.today_badge_bg;

                                let month_grid_canvas = canvas(
                                    move |bounds, _, _| {
                                        prepaint_bounds.set(bounds);
                                    },
                                    move |bounds, _, window, cx| {
                                        let Some(mc) = months_for_paint.get(m_idx) else {
                                            return;
                                        };
                                        let w = f32::from(bounds.size.width);
                                        if w <= 0.0 {
                                            return;
                                        }
                                        let cell_w = ((w - 6.0 * ST_YEAR_GAP) / 7.0).max(0.0);
                                        if cell_w <= 0.0 {
                                            return;
                                        }
                                        let ox = f32::from(bounds.origin.x);
                                        let oy = f32::from(bounds.origin.y);
                                        let col_stride = cell_w + ST_YEAR_GAP;
                                        let mouse_in_grid =
                                            bounds.contains(&window.mouse_position());
                                        let hovered_slot = if mouse_in_grid {
                                            ST_YEAR_HOVER_CELL
                                                .with(|c| c.get())
                                                .filter(|(hy, hm, _)| *hy == year && *hm == m_idx)
                                                .map(|(_, _, s)| s)
                                        } else {
                                            None
                                        };
                                        let base_font = window.text_style().font();
                                        let font_medium = Font {
                                            weight: FontWeight::MEDIUM,
                                            ..base_font
                                        };

                                        for (day_idx, &(d, dom)) in mc.day_cells.iter().enumerate() {
                                            let slot = mc.leading_blanks + day_idx;
                                            if slot >= 42 {
                                                break;
                                            }
                                            let r = slot / 7;
                                            let c = slot % 7;
                                            let cx0 = ox + c as f32 * col_stride;
                                            let cy0 = oy + r as f32 * ST_YEAR_ROW_STRIDE;

                                            let is_today = d == today;
                                            let is_future = d > today;
                                            let is_hovered =
                                                !is_future && hovered_slot == Some(slot);
                                            let (mut fill, mut fg) = match dom {
                                                Some((col, ms)) => {
                                                    let hours = (ms as f32 / 3_600_000.0)
                                                        .clamp(0.2, 10.0);
                                                    let a = (0.26 + (hours / 10.0) * 0.66)
                                                        .clamp(0.26, 0.92);
                                                    (
                                                        Hsla::from(rgb(col)).alpha(a),
                                                        heatmap_cell_text_color(col, a, dark),
                                                    )
                                                }
                                                None => (
                                                    empty_fill,
                                                    if is_future { future_fg } else { empty_fg },
                                                ),
                                            };
                                            if is_hovered {
                                                fill = fill.alpha(fill.a * 0.82);
                                                fg = fg.alpha(fg.a * 0.82);
                                            }
                                            let border_col = if is_today {
                                                if is_hovered {
                                                    today_border.alpha(today_border.a * 0.82)
                                                } else {
                                                    today_border
                                                }
                                            } else {
                                                gpui::transparent_black()
                                            };

                                            window.paint_quad(PaintQuad {
                                                bounds: Bounds::new(
                                                    point(px(cx0), px(cy0)),
                                                    size(px(cell_w), px(ST_YEAR_CELL_H)),
                                                ),
                                                corner_radii: Corners::all(px(4.0)),
                                                background: fill.into(),
                                                border_widths: if is_today {
                                                    Edges::all(px(1.0))
                                                } else {
                                                    Edges::default()
                                                },
                                                border_color: border_col,
                                                border_style: BorderStyle::Solid,
                                            });

                                            let label = SharedString::new_static(
                                                ST_DAY_LABELS[(d.day() as usize).min(31)],
                                            );
                                            let run = TextRun {
                                                len: label.len(),
                                                font: font_medium.clone(),
                                                color: fg,
                                                background_color: None,
                                                underline: None,
                                                strikethrough: None,
                                            };
                                            let shaped = window.text_system().shape_line(
                                                label,
                                                px(8.5),
                                                &[run],
                                                None,
                                            );
                                            let _ = shaped.paint(
                                                point(px(cx0), px(cy0)),
                                                px(ST_YEAR_CELL_H),
                                                TextAlign::Center,
                                                Some(px(cell_w)),
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )
                                .w_full()
                                .h(px(ST_YEAR_GRID_H));

                                let is_hovering_valid_cell = ST_YEAR_HOVER_CELL.with(|cell| {
                                    cell.get()
                                        .is_some_and(|(hy, hm, _)| hy == year && hm == m_idx)
                                });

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
                                            .px_1()
                                            .py(px(2.0))
                                            .rounded(px(6.0))
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.anchor_date = first_day;
                                                this.selected_date = first_day;
                                                this.mini_month = first_day;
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
                                    .child(
                                        div()
                                            .id(("st-yr-grid", m_idx))
                                            .w_full()
                                            .h(px(ST_YEAR_GRID_H))
                                            .cursor(if is_hovering_valid_cell {
                                                CursorStyle::PointingHand
                                            } else {
                                                CursorStyle::Arrow
                                            })
                                            .on_mouse_move(cx.listener(
                                                move |_this, ev: &MouseMoveEvent, _window, cx| {
                                                    let hit = hit_test_st_year_cell(
                                                        move_bounds.get(),
                                                        ev.position,
                                                        leading_blanks,
                                                        days_in_month,
                                                    )
                                                    .and_then(|slot| {
                                                        let day_num =
                                                            (slot - leading_blanks + 1) as u32;
                                                        let d = NaiveDate::from_ymd_opt(
                                                            year, m_num, day_num,
                                                        )?;
                                                        (d <= today)
                                                            .then_some((year, m_idx, slot))
                                                    });
                                                    let changed = ST_YEAR_HOVER_CELL.with(|cell| {
                                                        if cell.get() != hit {
                                                            cell.set(hit);
                                                            true
                                                        } else {
                                                            false
                                                        }
                                                    });
                                                    if changed {
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                            .on_hover(cx.listener(
                                                move |_this, hovered: &bool, _window, cx| {
                                                    if !*hovered {
                                                        let cleared =
                                                            ST_YEAR_HOVER_CELL.with(|cell| {
                                                                if cell.get().is_some_and(
                                                                    |(hy, hm, _)| {
                                                                        hy == year && hm == m_idx
                                                                    },
                                                                ) {
                                                                    cell.set(None);
                                                                    true
                                                                } else {
                                                                    false
                                                                }
                                                            });
                                                        if cleared {
                                                            cx.notify();
                                                        }
                                                    }
                                                },
                                            ))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, ev: &MouseDownEvent, _window, cx| {
                                                        let Some(slot) = hit_test_st_year_cell(
                                                            click_bounds.get(),
                                                            ev.position,
                                                            leading_blanks,
                                                            days_in_month,
                                                        ) else {
                                                            return;
                                                        };
                                                        let day_num =
                                                            (slot - leading_blanks + 1) as u32;
                                                        let Some(d) = NaiveDate::from_ymd_opt(
                                                            year, m_num, day_num,
                                                        ) else {
                                                            return;
                                                        };
                                                        if d > today {
                                                            return;
                                                        }
                                                        ST_YEAR_HOVER_CELL
                                                            .with(|cell| cell.set(None));
                                                        cx.stop_propagation();
                                                        this.jump_to_screen_time_day(d, cx);
                                                    },
                                                ),
                                            )
                                            .child(month_grid_canvas),
                                    )
                                    .child(render_category_proportion_bar(
                                        &mc.categories,
                                        mc.total_ms,
                                        4.5,
                                        pal,
                                    ))
                                    .into_any_element()
                            }))
                    })),
            )
            .into_any_element()
    }

    /// 磨砂详情浮卡（`open_t` 由 `Day0App::render()` 无条件弹簧评估，精准高度防裁切，含清洗标题/站点明细与「转为日程」）。
    pub(crate) fn render_screen_time_popover(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_open = self.screen_time.inspected.is_some();
        if !is_open && open_t <= 0.03 {
            return None;
        }
        let (block, anchor) = self
            .screen_time
            .inspected
            .as_ref()
            .or(self.screen_time.last_inspected.as_ref())?
            .clone();
        let reduce = cx.reduce_motion();
        let dark = self.prefs.dark_mode;
        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let glass_tokens = is_glass.then(|| pal.glass(dark));
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);

        let ot = if reduce {
            if is_open { 1.0_f32 } else { 0.0_f32 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        if reduce && !is_open {
            return None;
        }
        let elapsed = self
            .screen_time
            .inspected_at
            .map(|t| t.elapsed().as_secs_f32());
        if is_open && !reduce && elapsed.is_some_and(|e| e < 0.42) {
            window.request_animation_frame();
        }

        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(600.0);
        let vp_h = f32::from(vp.height).max(460.0);
        let pop_w = 320.0_f32;

        // 精准估算内容高度（含子域名行、清洗主标题与底部按钮），彻底防止底部「转为日程」被视口裁切
        let domain_rows: usize = block
            .apps
            .iter()
            .take(12)
            .map(|a| if a.is_browser { a.domains.len().min(5) } else { 0 })
            .sum();
        let list_est_h = (block.apps.len().min(12) as f32 * 40.0 + domain_rows as f32 * 19.0)
            .min(264.0)
            .max(44.0);
        let title_extra = if block.primary_title.is_some() { 18.0 } else { 0.0 };
        let est_h = (156.0 + title_extra + list_est_h).min((vp_h - 84.0).max(260.0));

        let ax = f32::from(anchor.x);
        let ay = f32::from(anchor.y);
        let left = if ax + 18.0 + pop_w <= vp_w - 14.0 {
            ax + 18.0
        } else {
            (ax - pop_w - 18.0).max(14.0)
        };
        let top = (ay - est_h * 0.30).clamp(62.0, (vp_h - est_h - 16.0).max(62.0));
        let slide_y = if reduce { 0.0 } else { (1.0 - ot) * 8.0 };

        let date_range_str = format!(
            "{}/{} {}–{}",
            block.date.month(),
            block.date.day(),
            format_minutes(block.start_min),
            format_minutes(block.end_min),
        );
        let active_str = format!(
            "{} {}",
            txt.st_active_prefix,
            format_duration_ms(block.active_ms),
        );
        let overflow_apps = block.apps.len().saturating_sub(12);
        let convert_block = block.clone();
        let icon_cache = self.screen_time.image_cache_entity(cx);
        let (h_y, h_o) = cascade_in(elapsed, 0, 0.028, 6.0, reduce);
        let (l_y, l_o) = cascade_in(elapsed, 1, 0.032, 8.0, reduce);

        Some(
            div()
                .id("st-popover-backdrop")
                .absolute()
                .inset_0()
                .when(is_open, |el| {
                    el.occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.close_screen_time_inspector(cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.close_screen_time_inspector(cx);
                            }),
                        )
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            this.close_screen_time_inspector(cx);
                        }))
                })
                .child(
                    v_flex()
                        .id("st-popover-card")
                        .absolute()
                        .left(px(left))
                        .top(px(top + slide_y))
                        .w(px(pop_w))
                        .rounded(px(16.0))
                        .when_some(glass_tokens, |el, g| {
                            el.bg(g.popover_bg)
                                .border_1()
                                .border_color(g.border)
                                .shadow(glass_panel_shadows(&g))
                        })
                        .when(glass_tokens.is_none(), |el| {
                            el.bg(if dark {
                                Hsla::from(rgb(0x1E2028)).alpha(0.97)
                            } else {
                                gpui::white().alpha(0.97)
                            })
                            .border_1()
                            .border_color(if dark {
                                gpui::white().alpha(0.12)
                            } else {
                                gpui::black().alpha(0.09)
                            })
                            .shadow_xl()
                        })
                        .opacity(smoothstep(0.0, 0.78, ot))
                        .p_4()
                        .gap_3()
                        .when(is_open, |el| {
                            el.occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                        })
                        .when_some(glass_tokens, |el, g| {
                            let blobs = self.glass_blobs.borrow();
                            el.child(render_glass_ambient_layer(
                                left,
                                top + slide_y,
                                pop_w,
                                est_h,
                                16.0,
                                42.0,
                                if dark { 0.32 } else { 0.38 },
                                &blobs,
                                reduce,
                            ))
                            .child(render_glass_top_rim(12.0, g.rim_light))
                        })
                        // 1. 顶部主分类/主题名 + 清洗标题 + 占比进度条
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
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .w(px(8.0))
                                                        .h(px(8.0))
                                                        .rounded(px(999.0))
                                                        .flex_shrink_0()
                                                        .bg(rgb(block.dominant_color)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(15.0))
                                                        .font_bold()
                                                        .text_color(pal.text_primary)
                                                        .truncate()
                                                        .child(block.dominant_cat_name.clone()),
                                                ),
                                        ),
                                )
                                .when_some(
                                    block
                                        .primary_title
                                        .as_ref()
                                        .filter(|t| *t != &block.dominant_cat_name),
                                    |el, title| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(pal.text_primary.alpha(0.86))
                                                .truncate()
                                                .child(title.clone()),
                                        )
                                    },
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(pal.text_secondary)
                                        .child(date_range_str)
                                        .child(active_str),
                                )
                                .child(div().pt_1().child(render_category_proportion_bar(
                                    &block.categories,
                                    block.active_ms,
                                    5.5,
                                    pal,
                                ))),
                        )
                        // 2. 应用与浏览器子域名明细（外包动效容器，内层独立滚动防坐标错位）
                        .child(
                            div()
                                .relative()
                                .top(px(l_y))
                                .opacity(l_o)
                                .w_full()
                                .child(
                                    div()
                                        .id("st-popover-apps-scroll")
                                        .w_full()
                                        .max_h(px(264.0))
                                        .overflow_y_scrollbar()
                                        .child(
                                            v_flex()
                                                .w_full()
                                                .gap_2()
                                                .children(block.apps.iter().take(12).map(|app| {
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
                                                                            Some(&icon_cache),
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
                                                                        .text_color(
                                                                            pal.text_secondary,
                                                                        )
                                                                        .child(format_duration_ms(
                                                                            app.duration_ms,
                                                                        )),
                                                                ),
                                                        )
                                                        .when(
                                                            app.is_browser
                                                                && !app.domains.is_empty(),
                                                            |el| {
                                                                el.child(
                                                                    v_flex()
                                                                        .pl(px(28.0))
                                                                        .gap(px(3.0))
                                                                        .children(
                                                                            app.domains
                                                                                .iter()
                                                                                .take(5)
                                                                                .map(|dom| {
                                                                                    let label = if dom
                                                                                        .friendly_name
                                                                                        .eq_ignore_ascii_case(
                                                                                            &dom.domain,
                                                                                        )
                                                                                    {
                                                                                        dom.domain
                                                                                            .clone()
                                                                                    } else {
                                                                                        format!(
                                                                                            "{} · {}",
                                                                                            dom.friendly_name,
                                                                                            dom.domain
                                                                                        )
                                                                                    };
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
                                                                                                        .text_size(px(11.0))
                                                                                                        .text_color(
                                                                                                            pal.text_secondary,
                                                                                                        )
                                                                                                        .truncate()
                                                                                                        .child(label),
                                                                                                ),
                                                                                        )
                                                                                        .child(
                                                                                            div()
                                                                                                .flex_shrink_0()
                                                                                                .text_size(px(10.5))
                                                                                                .text_color(
                                                                                                    pal.text_muted,
                                                                                                )
                                                                                                .child(
                                                                                                    format_duration_ms(
                                                                                                        dom.duration_ms,
                                                                                                    ),
                                                                                                ),
                                                                                        )
                                                                                }),
                                                                        ),
                                                                )
                                                            },
                                                        )
                                                }))
                                                .when(overflow_apps > 0, |el| {
                                                    el.child(
                                                        div()
                                                            .pt(px(2.0))
                                                            .text_size(px(10.5))
                                                            .text_color(pal.text_muted)
                                                            .child(format!("+{overflow_apps}")),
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
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(pal.today_badge_bg)
                                        .when(is_open, |el| {
                                            el.cursor_pointer().on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.convert_st_block_to_event(
                                                        convert_block.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ))
                                        })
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

    /// 屏幕时间聚合粒度触发胶囊（在「屏幕时间周视图」与「网格对照模式」顶栏复用，动态上报锚点供下拉菜单对齐）。
    pub(crate) fn render_st_bucket_trigger(
        &self,
        pal: Day0Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let txt = UiText::of(self.prefs.lang);
        let eff = self.effective_screen_time_bucket_mins();
        let label = if self.prefs.st_bucket_auto {
            let compact = if eff >= 60 {
                "1h".to_string()
            } else {
                format!("{eff}m")
            };
            format!("{}·{compact}", txt.st_bucket_auto)
        } else if self.prefs.screen_time_bucket_mins >= 60 {
            "1 h".to_string()
        } else {
            format!("{} min", self.prefs.screen_time_bucket_mins)
        };
        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let glass_tokens = is_glass.then(|| pal.glass(self.prefs.dark_mode));
        div()
            .id("st-bucket-trigger")
            .relative()
            .flex_shrink_0()
            .h(px(28.0))
            .px_2p5()
            .rounded(px(999.0))
            .when_some(glass_tokens, |el, g| {
                el.bg(g.button_bg)
                    .border_1()
                    .border_color(if self.screen_time.bucket_menu_open {
                        pal.today_badge_bg.alpha(0.55)
                    } else {
                        g.border
                    })
                    .shadow(glass_capsule_shadows(&g))
                    .hover(move |s| s.bg(g.button_hover))
            })
            .when(glass_tokens.is_none(), |el| {
                el.bg(pal.bg_pill)
                    .border_1()
                    .border_color(if self.screen_time.bucket_menu_open {
                        pal.today_badge_bg.alpha(0.55)
                    } else {
                        pal.border
                    })
                    .hover(|s| s.bg(pal.bg_hover))
            })
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.screen_time.bucket_menu_open = !this.screen_time.bucket_menu_open;
                this.span_menu_open = false;
                cx.notify();
            }))
            .child(self.st_bucket_btn_bounds.overlay())
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(pal.text_primary)
                    .child(label),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .size(px(11.5))
                    .text_color(pal.text_muted),
            )
            .into_any_element()
    }

    /// 屏幕时间分桶粒度浮出选择菜单（`自动` + `5m / 15m / 30m / 1h`），关闭淡出期间禁响应点击防误触。
    pub(crate) fn render_st_bucket_menu(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const MENU_W: f32 = 114.0;
        let reduce = cx.reduce_motion();
        let is_open = self.screen_time.bucket_menu_open;
        let txt = UiText::of(self.prefs.lang);
        let auto_bucket = adaptive_bucket_mins_for_hour_height(self.prefs.hour_height);
        let auto_compact = if auto_bucket >= 60 {
            "1h".to_string()
        } else {
            format!("{auto_bucket}m")
        };
        let auto_active = self.prefs.st_bucket_auto;
        let slide_y = if reduce {
            0.0
        } else {
            (1.0 - open_t.clamp(0.0, 1.0)) * -8.0
        };
        let opacity = if reduce {
            if is_open { 1.0 } else { 0.0 }
        } else {
            smoothstep(0.0, 0.85, open_t.clamp(0.0, 1.0))
        };
        let win_w = f32::from(window.viewport_size().width).max(600.0);
        let btn_bounds = self.st_bucket_btn_bounds.get();
        let btn_w = f32::from(btn_bounds.size.width);
        let (menu_left, menu_top) = if btn_w > 1.0 {
            let center_x = f32::from(btn_bounds.origin.x) + btn_w * 0.5;
            let left = (center_x - MENU_W * 0.5).clamp(12.0, (win_w - MENU_W - 12.0).max(12.0));
            let top = f32::from(btn_bounds.origin.y + btn_bounds.size.height) + 6.0;
            (left, top)
        } else {
            ((win_w - MENU_W - 126.0).max(12.0), 86.0)
        };
        let dark = self.prefs.dark_mode;
        let is_glass = self.prefs.ui_theme == UiTheme::Glass;
        let glass_tokens = is_glass.then(|| pal.glass(dark));
        div()
            .id("st-bucket-backdrop")
            .absolute()
            .inset_0()
            .when(is_open, |el| {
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
                    .top(px(menu_top + slide_y))
                    .left(px(menu_left))
                    .w(px(MENU_W))
                    .p(px(5.0))
                    .rounded(px(13.0))
                    .when_some(glass_tokens, |el, g| {
                        el.bg(g.popover_bg)
                            .border_1()
                            .border_color(g.border)
                            .shadow(glass_panel_shadows(&g))
                    })
                    .when(glass_tokens.is_none(), |el| {
                        el.bg(pal.bg_elevated)
                            .border_1()
                            .border_color(pal.border)
                            .shadow_lg()
                    })
                    .opacity(opacity)
                    .gap(px(2.0))
                    .when(is_open, |el| {
                        el.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
                    .when_some(glass_tokens, |el, g| {
                        let blobs = self.glass_blobs.borrow();
                        el.child(render_glass_ambient_layer(
                            menu_left,
                            menu_top + slide_y,
                            MENU_W,
                            165.0,
                            13.0,
                            36.0,
                            if dark { 0.30 } else { 0.36 },
                            &blobs,
                            reduce,
                        ))
                        .child(render_glass_top_rim(10.0, g.rim_light))
                    })
                    .child(
                        div()
                            .id("st-bucket-opt-auto")
                            .h(px(26.0))
                            .px_2p5()
                            .rounded(px(7.5))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .when(is_open, |el| {
                                el.cursor_pointer()
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_screen_time_bucket_auto(cx);
                                    }))
                            })
                            .child(txt.st_bucket_auto)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_normal()
                                            .text_color(pal.text_muted)
                                            .child(auto_compact),
                                    )
                                    .when(auto_active, |el| {
                                        el.child(
                                            Icon::new(IconName::Check)
                                                .size(px(12.0))
                                                .text_color(pal.today_badge_bg),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .h(px(1.0))
                            .mx_1p5()
                            .my(px(2.0))
                            .bg(pal.border.alpha(0.75)),
                    )
                    .children(BUCKET_GRANULARITIES.into_iter().map(|m| {
                        let active =
                            !self.prefs.st_bucket_auto && self.prefs.screen_time_bucket_mins == m;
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
                            .text_xs()
                            .font_medium()
                            .text_color(pal.text_primary)
                            .when(is_open, |el| {
                                el.cursor_pointer()
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_screen_time_bucket_mins(m, cx);
                                    }))
                            })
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

/// 渲染水平分段彩色占比进度条（`flex_shrink` + `overflow_hidden` 杜绝 `gap` 叠加溢出）。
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
        .rounded(px(999.0))
        .overflow_hidden()
        .gap(px(2.0))
        .children(visible.into_iter().map(|c| {
            let pct = (c.duration_ms as f32 / vis_sum as f32).clamp(0.04, 1.0);
            div()
                .w(relative(pct))
                .flex_shrink(1.0)
                .min_w(px(3.0))
                .h_full()
                .rounded(px(999.0))
                .bg(rgb(c.color_hex))
        }))
        .into_any_element()
}

/// 渲染真实 ClipFlow 应用 PNG 图标（圆角直接写在 `img(...)` 上，零 `PathBuf` 克隆并绑定有界 LRU 图标缓存）。
fn render_mini_app_icon(
    path: Option<&Arc<Path>>,
    fallback_color: u32,
    size_px: f32,
    cache: Option<&Entity<ScreenTimeImageCache>>,
) -> AnyElement {
    if let Some(p) = path {
        return img(Arc::clone(p))
            .when_some(cache, |el, c| el.image_cache(c))
            .w(px(size_px))
            .h(px(size_px))
            .rounded(px((size_px * 0.24).clamp(2.5, 5.0)))
            .object_fit(ObjectFit::Contain)
            .flex_shrink_0()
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

/// 简洁版日视图泳道列头图标（优先真实 PNG，零 `PathBuf` 克隆，缺失时渲染和谐圆角首字徽章，如「其」/「B」）。
fn render_lane_header_icon(
    path: Option<&Arc<Path>>,
    label: &str,
    accent_hex: u32,
    is_rest: bool,
    dark: bool,
) -> AnyElement {
    if let Some(p) = path {
        return img(Arc::clone(p))
            .w(px(20.0))
            .h(px(20.0))
            .rounded(px(5.0))
            .object_fit(ObjectFit::Contain)
            .flex_shrink_0()
            .into_any_element();
    }
    let ch = label.chars().next().unwrap_or('·').to_uppercase().to_string();
    let accent: Hsla = rgb(accent_hex).into();
    div()
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(5.5))
        .flex_shrink_0()
        .bg(accent.alpha(if dark {
            if is_rest { 0.24 } else { 0.28 }
        } else {
            0.16
        }))
        .border_1()
        .border_color(accent.alpha(0.36))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.5))
        .font_bold()
        .text_color(accent)
        .child(ch)
        .into_any_element()
}
