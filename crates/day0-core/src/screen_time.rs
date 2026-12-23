//! ClipFlow 屏幕时间只读 SQLite WAL 直连引擎与 Hindsight 风格时间分桶聚合器。
//!
//! 第一性原理设计：
//! - 零常驻网络/IPC 服务：直接以 `SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only = ON` 打开 ClipFlow `chenocr.db` WAL 快照；
//!   即使 ClipFlow 未启动也能 `< 2ms` 秒开历史轨迹；ClipFlow 运行时读写并发互不阻塞，按 `PRAGMA data_version` 轻量感知新写入；
//! - 复用 ClipFlow `categories.json` 分类规则与 `<data_dir>/app-icons/*.png` 高清应用图标，分类与视觉 100% 一致；
//! - 固定时间桶（`5 / 15 / 30 / 60m`，默认 `15m`）主导分类合并算法：滤除 5 秒碎片切屏噪声，产出整洁可读的 Hindsight 时间块与详情明细。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{Duration, Local, NaiveDate, TimeZone};
use rusqlite::{Connection, OpenFlags, params};
use serde::Deserialize;

use crate::model::{AppLang, CalendarColor};

pub const BUCKET_GRANULARITIES: [u16; 4] = [5, 15, 30, 60];

const BROWSER_EXES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "arc.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "zen.exe",
    "floorp.exe",
    "waterfox.exe",
    "tabbit browser.exe",
    "tabbit.exe",
    "safari",
];

// ───────────────────────── 数据模型 ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainUsage {
    pub domain: String,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUsage {
    pub app_id: i64,
    pub exe_key: String,
    pub display_name: String,
    pub icon_path: Option<PathBuf>,
    pub category_id: String,
    pub category_name: String,
    pub category_color: u32,
    pub duration_ms: i64,
    pub is_browser: bool,
    pub domains: Vec<DomainUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryShare {
    pub category_id: String,
    pub name: String,
    pub color_hex: u32,
    pub duration_ms: i64,
}

/// 合并后的 Hindsight 时间块（例如 `12:00–13:00 · 开发编程 · 活跃 38m`）。
#[derive(Clone, Debug)]
pub struct ScreenTimeBlock {
    pub date: NaiveDate,
    pub start_min: u16,
    pub end_min: u16,
    pub dominant_cat_id: String,
    pub dominant_cat_name: String,
    pub dominant_color: u32,
    pub active_ms: i64,
    pub categories: Vec<CategoryShare>,
    pub apps: Vec<AppUsage>,
}

impl ScreenTimeBlock {
    /// 映射到最贴合的 Day0 6 色语义，方便「一键转为日程」落入规划日历。
    pub fn suggested_calendar_color(&self) -> CalendarColor {
        match self.dominant_cat_id.as_str() {
            "development" | "work" | "browsing" => CalendarColor::Sky,
            "office" | "communication" => CalendarColor::Mint,
            "design" | "ai" | "video_creation" => CalendarColor::Lavender,
            "entertainment" | "video" | "music" => CalendarColor::Amber,
            "games" => CalendarColor::Coral,
            _ => CalendarColor::Slate,
        }
    }

    pub fn suggested_event_title(&self) -> String {
        if let Some(top_app) = self.apps.first() {
            if top_app.is_browser {
                if let Some(top_dom) = top_app.domains.first() {
                    return format!("{} · {}", self.dominant_cat_name, top_dom.domain);
                }
            }
            format!("{} · {}", self.dominant_cat_name, top_app.display_name)
        } else {
            self.dominant_cat_name.clone()
        }
    }
}

/// 单日聚合结果（同时服务于日/周分桶视图、网格「对照」双轨及月视图每日 Top 4）。
#[derive(Clone, Debug)]
pub struct ScreenTimeDayData {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub categories: Vec<CategoryShare>,
    pub blocks: Vec<ScreenTimeBlock>,
}

/// 轻量单日分类汇总（服务于月视图 42 天与年视图 365 天高速查询，不构建分桶详情）。
#[derive(Clone, Debug)]
pub struct ScreenTimeDaySummary {
    pub date: NaiveDate,
    pub total_active_ms: i64,
    pub categories: Vec<CategoryShare>,
}

impl ScreenTimeDaySummary {
    pub fn dominant_color(&self) -> Option<u32> {
        self.categories.first().map(|c| c.color_hex)
    }
}

// ───────────────────────── categories.json 解析与分类引擎 ─────────────────────────

#[derive(Clone, Debug, Deserialize)]
struct RawCategoryDef {
    id: String,
    name: String,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct RawCategoryRule {
    #[serde(default)]
    exe: Option<String>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    title_contains: Option<String>,
    category_id: String,
}

#[derive(Clone, Debug, Deserialize)]
struct RawCategoriesFile {
    #[serde(default)]
    categories: Vec<RawCategoryDef>,
    #[serde(default)]
    rules: Vec<RawCategoryRule>,
}

#[derive(Clone, Debug)]
pub struct CategoryMeta {
    pub id: String,
    pub name: String,
    pub color_hex: u32,
}

#[derive(Clone, Debug)]
struct CompiledRule {
    exe_lower: Option<String>,
    domain_lower: Option<String>,
    title_lower: Option<String>,
    category_id: String,
}

#[derive(Clone, Debug)]
pub struct CategoryClassifier {
    cats: HashMap<String, CategoryMeta>,
    rules: Vec<CompiledRule>,
}

impl CategoryClassifier {
    pub fn load_from_dir(data_dir: &Path, lang: AppLang) -> Self {
        let path = data_dir.join("categories.json");
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<RawCategoriesFile>(&raw) {
                if !parsed.categories.is_empty() {
                    return Self::from_parsed(parsed, lang);
                }
            }
        }
        Self::builtin_default(lang)
    }

    fn from_parsed(file: RawCategoriesFile, lang: AppLang) -> Self {
        let mut cats = HashMap::with_capacity(file.categories.len() + 4);
        let parent_colors: HashMap<String, u32> = file
            .categories
            .iter()
            .filter_map(|c| {
                c.color
                    .as_deref()
                    .and_then(parse_hex_color)
                    .map(|col| (c.id.clone(), col))
            })
            .collect();

        for def in file.categories {
            let color_hex = def
                .color
                .as_deref()
                .and_then(parse_hex_color)
                .or_else(|| {
                    def.parent_id
                        .as_deref()
                        .and_then(|p| parent_colors.get(p).copied())
                })
                .unwrap_or_else(|| fallback_color_for_id(&def.id));
            let name = localized_category_name(&def.id, &def.name, lang);
            cats.insert(
                def.id.clone(),
                CategoryMeta {
                    id: def.id,
                    name,
                    color_hex,
                },
            );
        }

        let rules = file
            .rules
            .into_iter()
            .filter(|r| cats.contains_key(&r.category_id))
            .map(|r| CompiledRule {
                exe_lower: r
                    .exe
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty()),
                domain_lower: r
                    .domain
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty()),
                title_lower: r
                    .title_contains
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty()),
                category_id: r.category_id,
            })
            .collect();

        let mut clf = Self { cats, rules };
        clf.ensure_stage_fallbacks(lang);
        clf
    }

    pub fn builtin_default(lang: AppLang) -> Self {
        let mut cats = HashMap::new();
        for (id, zh, ja, color) in [
            ("development", "开发编程", "開発", 0x4C7DF0),
            ("ai", "AI 助手", "AI", 0x9478E6),
            ("design", "设计与创作", "デザイン", 0xA678D6),
            ("office", "办公与笔记", "オフィス", 0x10B981),
            ("communication", "沟通协作", "連絡", 0x6366F1),
            ("work", "工作", "仕事", 0x14B8A6),
            ("browsing", "网页浏览", "ブラウジング", 0x3B82F6),
            ("entertainment", "娱乐休闲", "娯楽", 0xF59E0B),
            ("video", "影音视频", "動画", 0xEA8C38),
            ("music", "音乐音频", "音楽", 0xEC4899),
            ("games", "游戏", "ゲーム", 0xEF4444),
            ("utilities", "效率与系统", "ユーティリティ", 0x8B93A3),
        ] {
            cats.insert(
                id.to_string(),
                CategoryMeta {
                    id: id.to_string(),
                    name: match lang {
                        AppLang::Zh => zh.to_string(),
                        AppLang::Ja => ja.to_string(),
                    },
                    color_hex: color,
                },
            );
        }
        let mut clf = Self {
            cats,
            rules: Vec::new(),
        };
        clf.ensure_stage_fallbacks(lang);
        clf
    }

    fn ensure_stage_fallbacks(&mut self, lang: AppLang) {
        for (id, zh, ja, col) in [
            ("development", "开发编程", "開発", 0x4C7DF0),
            ("work", "工作", "仕事", 0x14B8A6),
            ("browsing", "网页浏览", "ブラウジング", 0x3B82F6),
            ("entertainment", "娱乐休闲", "娯楽", 0xF59E0B),
            ("utilities", "效率与系统", "ユーティリティ", 0x8B93A3),
        ] {
            self.cats
                .entry(id.to_string())
                .or_insert_with(|| CategoryMeta {
                    id: id.to_string(),
                    name: match lang {
                        AppLang::Zh => zh.to_string(),
                        AppLang::Ja => ja.to_string(),
                    },
                    color_hex: col,
                });
        }
    }

    /// 精确对齐 ClipFlow 分类优先级：域名规则 > 标题规则 > 进程 exe 规则 > stage 回退。
    pub fn classify(
        &self,
        exe_key: &str,
        domain: Option<&str>,
        raw_title: &str,
        stage: &str,
    ) -> &CategoryMeta {
        let exe_l = exe_key.trim().to_ascii_lowercase();
        let dom_l = domain
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty());
        let title_l = raw_title.to_ascii_lowercase();

        // 1. 优先命中域名规则（如 github.com → development、claude.ai → ai）
        if let Some(ref d) = dom_l {
            for r in &self.rules {
                if let Some(ref rd) = r.domain_lower {
                    if d == rd || d.ends_with(&format!(".{rd}")) {
                        if let Some(meta) = self.cats.get(&r.category_id) {
                            return meta;
                        }
                    }
                }
            }
        }
        // 2. 命中标题包含规则
        if !title_l.is_empty() {
            for r in &self.rules {
                if let Some(ref rt) = r.title_lower {
                    let exe_ok = r.exe_lower.as_deref().is_none_or(|re| re == exe_l);
                    if exe_ok && title_l.contains(rt.as_str()) {
                        if let Some(meta) = self.cats.get(&r.category_id) {
                            return meta;
                        }
                    }
                }
            }
        }
        // 3. 命中进程 exe 规则
        if !exe_l.is_empty() {
            for r in &self.rules {
                if r.domain_lower.is_none() && r.title_lower.is_none() {
                    if r.exe_lower.as_deref() == Some(exe_l.as_str()) {
                        if let Some(meta) = self.cats.get(&r.category_id) {
                            return meta;
                        }
                    }
                }
            }
        }
        // 4. 常见新工具内置兜底（即使 categories.json 未列入也能精准分类）
        if exe_l.contains("t3 code") || exe_l.contains("antigravity") || exe_l.contains("day0") {
            if let Some(m) = self.cats.get("development") {
                return m;
            }
        }
        if exe_l.contains("qqkit") {
            if let Some(m) = self.cats.get("communication") {
                return m;
            }
        }
        if exe_l.contains("clipflow") {
            if let Some(m) = self.cats.get("utilities") {
                return m;
            }
        }
        // 5. stage 兜底映射
        let fallback_id = match stage {
            "flow" => "development",
            "create" => "work",
            "distract" => "entertainment",
            _ if is_browser_exe(&exe_l) => "browsing",
            _ => "utilities",
        };
        self.cats
            .get(fallback_id)
            .or_else(|| self.cats.get("utilities"))
            .expect("stage fallback categories always exist")
    }
}

fn localized_category_name(id: &str, raw_name: &str, lang: AppLang) -> String {
    if lang == AppLang::Zh {
        return raw_name.to_string();
    }
    match id {
        "work" => "仕事",
        "development" => "開発",
        "design" => "デザイン",
        "office" => "オフィス",
        "communication" => "連絡",
        "ai" => "AI",
        "video_creation" => "制作",
        "browsing" => "ブラウジング",
        "entertainment" => "娯楽",
        "music" => "音楽",
        "video" => "動画",
        "games" => "ゲーム",
        "utilities" => "ツール",
        "files" => "ファイル",
        "system" => "システム",
        _ => raw_name,
    }
    .to_string()
}

fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

fn fallback_color_for_id(id: &str) -> u32 {
    match id {
        "development" => 0x4C7DF0,
        "work" => 0x14B8A6,
        "design" => 0xA678D6,
        "office" => 0x10B981,
        "communication" => 0x22C55E,
        "ai" => 0x8B5CF6,
        "browsing" => 0x3B82F6,
        "entertainment" | "video" => 0xF59E0B,
        "music" => 0xEC4899,
        "games" => 0xEF4444,
        _ => 0x8B93A3,
    }
}

pub fn is_browser_exe(exe_key: &str) -> bool {
    let key = exe_key.trim().to_ascii_lowercase();
    BROWSER_EXES.iter().any(|b| *b == key)
}

// ───────────────────────── ClipFlow 数据目录自动发现 ─────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClipFlowRuntimePointer {
    data_dir: Option<String>,
    db_path: Option<String>,
}

/// 按第一性原理零配置探测本机 ClipFlow 数据目录（支持自定义覆盖、环境变量、runtime.json、安装版与便携版）。
pub fn discover_clipflow_data_dir(override_dir: Option<&str>) -> Option<PathBuf> {
    let has_db = |dir: &Path| dir.join("chenocr.db").is_file();

    // 1. 用户手动指定的目录
    if let Some(raw) = override_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if has_db(&p) {
            return Some(p);
        }
        if p.file_name().is_some_and(|n| n == "chenocr.db") && p.is_file() {
            if let Some(parent) = p.parent() {
                return Some(parent.to_path_buf());
            }
        }
    }

    // 2. ClipFlow 插件启动器注入的环境变量
    if let Some(dir) = std::env::var_os("CLIPFLOW_DATA_DIR").filter(|s| !s.is_empty()) {
        let p = PathBuf::from(dir);
        if has_db(&p) {
            return Some(p);
        }
    }
    if let Some(db) = std::env::var_os("CLIPFLOW_DB_PATH").filter(|s| !s.is_empty()) {
        let p = PathBuf::from(db);
        if p.is_file() {
            if let Some(parent) = p.parent() {
                return Some(parent.to_path_buf());
            }
        }
    }

    // 3. ClipFlow 启动时发布的 `%LOCALAPPDATA%\ClipFlow\runtime.json`（优先）或 `%APPDATA%\ClipFlow\runtime.json`
    //    兼容绿色版与自定义数据目录，且不干扰 %APPDATA% 旧目录迁移
    for env_key in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(base) = std::env::var_os(env_key) {
            let rt_file = PathBuf::from(base).join("ClipFlow").join("runtime.json");
            if let Ok(raw) = std::fs::read_to_string(&rt_file) {
                if let Ok(ptr) = serde_json::from_str::<ClipFlowRuntimePointer>(&raw) {
                    if let Some(dir) = ptr.data_dir.map(PathBuf::from) {
                        if has_db(&dir) {
                            return Some(dir);
                        }
                    }
                    if let Some(db) = ptr.db_path.map(PathBuf::from) {
                        if db.is_file() {
                            if let Some(parent) = db.parent() {
                                return Some(parent.to_path_buf());
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. 回退候选池：同时探测插件上两级目录、开发相邻 `dev-app/data` 及 `%APPDATA%` 各历史安装目录，
    //    按 `max(mtime(chenocr.db), mtime(chenocr.db-wal))` 自动选择最新活跃库，避免命中陈旧遗留库。
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut push_if_valid = |p: PathBuf| {
        if has_db(&p) && !candidates.iter().any(|c| c == &p) {
            candidates.push(p);
        }
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(plugin_dir) = exe.parent() {
            if let Some(plugins_root) = plugin_dir.parent() {
                if let Some(cf_data) = plugins_root.parent() {
                    push_if_valid(cf_data.to_path_buf());
                }
            }
            let mut cur = plugin_dir;
            for _ in 0..5 {
                push_if_valid(cur.join("dev-app").join("data"));
                match cur.parent() {
                    Some(p) => cur = p,
                    None => break,
                }
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = cwd.as_path();
        for _ in 0..4 {
            push_if_valid(cur.join("dev-app").join("data"));
            match cur.parent() {
                Some(p) => cur = p,
                None => break,
            }
        }
    }

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let appdata = PathBuf::from(appdata);
        for name in ["ClipFlow", "DATO OCR", "DATO COR", "CHENOCR"] {
            push_if_valid(appdata.join(name));
        }
    }

    let db_freshness = |dir: &Path| -> std::time::SystemTime {
        let m_db = std::fs::metadata(dir.join("chenocr.db"))
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        let m_wal = std::fs::metadata(dir.join("chenocr.db-wal"))
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        m_db.max(m_wal)
    };

    candidates.into_iter().max_by_key(|dir| db_freshness(dir))
}

// ───────────────────────── 只读 SQLite WAL 连接与聚合引擎 ─────────────────────────

struct RawSessionRow {
    start_ms: i64,
    end_ms: i64,
    app_id: i64,
    exe_key: String,
    display_name: String,
    icon_rel_path: Option<String>,
    raw_title: String,
    domain: Option<String>,
    stage: String,
}

pub struct ClipFlowScreenTimeReader {
    data_dir: PathBuf,
    conn: Connection,
    classifier: CategoryClassifier,
    lang: AppLang,
    icon_cache: HashMap<String, Option<PathBuf>>,
}

impl ClipFlowScreenTimeReader {
    /// 严格只读打开 ClipFlow `chenocr.db`（WAL 并发读不锁写，零写入权限）。
    pub fn open(data_dir: PathBuf, lang: AppLang) -> Result<Self, String> {
        let db_file = data_dir.join("chenocr.db");
        if !db_file.is_file() {
            return Err(format!("未找到 ClipFlow 数据库：{}", db_file.display()));
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&db_file, flags)
            .map_err(|e| format!("只读打开 ClipFlow 数据库失败：{e}"))?;
        let _ = conn.execute_batch(
            "PRAGMA query_only = ON;
             PRAGMA busy_timeout = 1500;
             PRAGMA temp_store = MEMORY;",
        );
        // 快速校验存在 sr_sessions 表
        let has_sr: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='sr_sessions')",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v != 0)
            .unwrap_or(false);
        if !has_sr {
            return Err("该数据库尚未包含屏幕时间数据表（sr_sessions）".to_string());
        }
        let classifier = CategoryClassifier::load_from_dir(&data_dir, lang);
        Ok(Self {
            data_dir,
            conn,
            classifier,
            lang,
            icon_cache: HashMap::new(),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn set_lang(&mut self, lang: AppLang) {
        if self.lang != lang {
            self.lang = lang;
            self.classifier = CategoryClassifier::load_from_dir(&self.data_dir, lang);
        }
    }

    /// 极轻量检测 ClipFlow 进程是否向 WAL 提交了新事务（微秒级开销）。
    pub fn data_version(&self) -> u64 {
        self.conn
            .query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .map(|v| v as u64)
            .unwrap_or(0)
    }

    pub fn reload_categories(&mut self) {
        self.classifier = CategoryClassifier::load_from_dir(&self.data_dir, self.lang);
    }

    fn resolve_icon(&mut self, rel: Option<&str>) -> Option<PathBuf> {
        let rel = rel?.trim();
        if rel.is_empty() {
            return None;
        }
        if let Some(cached) = self.icon_cache.get(rel) {
            return cached.clone();
        }
        let full = self.data_dir.join(rel);
        let resolved = full.is_file().then_some(full);
        self.icon_cache.insert(rel.to_string(), resolved.clone());
        resolved
    }

    /// 查询 `[start_date, end_date]`（含两端）每天的 Hindsight 分桶合并时间块与汇总。
    pub fn query_range_days(
        &mut self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        bucket_mins: u16,
    ) -> Result<Vec<ScreenTimeDayData>, String> {
        let bucket_mins = normalize_bucket_mins(bucket_mins);
        let range_start_ms = local_day_start_ms(start_date);
        let range_end_ms = local_day_start_ms(end_date + Duration::days(1));
        let rows = self.fetch_raw_sessions(range_start_ms, range_end_ms)?;

        let mut days_out = Vec::new();
        let mut day = start_date;
        while day <= end_date {
            let d_start = local_day_start_ms(day);
            let d_end = local_day_start_ms(day + Duration::days(1));
            let day_data = self.aggregate_day_blocks(day, d_start, d_end, bucket_mins, &rows);
            days_out.push(day_data);
            day += Duration::days(1);
        }
        Ok(days_out)
    }

    /// 高速查询 `[start_date, end_date]`（如月视图 42 天、年视图 365 天）每日分类汇总，不构建细粒度分桶。
    pub fn query_daily_summaries(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<HashMap<NaiveDate, ScreenTimeDaySummary>, String> {
        let range_start_ms = local_day_start_ms(start_date);
        let range_end_ms = local_day_start_ms(end_date + Duration::days(1));
        let rows = self.fetch_raw_sessions(range_start_ms, range_end_ms)?;

        // date -> (cat_id -> (name, color, ms))
        let mut by_day: HashMap<NaiveDate, HashMap<String, (String, u32, i64)>> = HashMap::new();

        for r in &rows {
            let s_clamped = r.start_ms.max(range_start_ms);
            let e_clamped = r.end_ms.min(range_end_ms);
            if e_clamped <= s_clamped {
                continue;
            }
            let meta = self.classifier.classify(
                &r.exe_key,
                r.domain.as_deref(),
                &r.raw_title,
                &r.stage,
            );
            // 跨日切片（几乎所有会话都在单日内，循环只走 1 次）
            let mut cur_ms = s_clamped;
            while cur_ms < e_clamped {
                let Some(dt) = Local.timestamp_millis_opt(cur_ms).single() else {
                    break;
                };
                let d = dt.date_naive();
                let next_day_ms = local_day_start_ms(d + Duration::days(1));
                let seg_end = e_clamped.min(next_day_ms);
                let dur = (seg_end - cur_ms).max(0);
                if dur > 0 && d >= start_date && d <= end_date {
                    let day_map = by_day.entry(d).or_default();
                    let entry = day_map
                        .entry(meta.id.clone())
                        .or_insert_with(|| (meta.name.clone(), meta.color_hex, 0));
                    entry.2 += dur;
                }
                if seg_end <= cur_ms {
                    break;
                }
                cur_ms = seg_end;
            }
        }

        let mut out = HashMap::with_capacity(by_day.len());
        for (date, cat_map) in by_day {
            let mut categories: Vec<CategoryShare> = cat_map
                .into_iter()
                .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                    category_id,
                    name,
                    color_hex,
                    duration_ms,
                })
                .collect();
            categories.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));
            let total_active_ms: i64 = categories.iter().map(|c| c.duration_ms).sum();
            out.insert(
                date,
                ScreenTimeDaySummary {
                    date,
                    total_active_ms,
                    categories,
                },
            );
        }
        Ok(out)
    }

    fn fetch_raw_sessions(&self, start_ms: i64, end_ms: i64) -> Result<Vec<RawSessionRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.start_ms, s.end_ms, COALESCE(s.app_id, 0),
                        COALESCE(a.exe_key, ''), COALESCE(a.display_name, a.exe_key, 'Unknown'),
                        a.icon_rel_path,
                        COALESCE(t.raw_title, ''), t.domain,
                        COALESCE(s.stage, 'browse')
                 FROM sr_sessions s
                 LEFT JOIN sr_apps a ON a.id = s.app_id
                 LEFT JOIN sr_title_dict t ON t.id = s.title_id
                 WHERE s.end_ms > ?1 AND s.start_ms < ?2
                   AND COALESCE(s.stage, '') != 'away'
                   AND COALESCE(s.source, '') != 'away'
                 ORDER BY s.start_ms ASC",
            )
            .map_err(|e| format!("预编译屏幕时间查询失败：{e}"))?;

        let iter = stmt
            .query_map(params![start_ms, end_ms], |row| {
                Ok(RawSessionRow {
                    start_ms: row.get(0)?,
                    end_ms: row.get(1)?,
                    app_id: row.get(2)?,
                    exe_key: row.get(3)?,
                    display_name: row.get(4)?,
                    icon_rel_path: row.get(5)?,
                    raw_title: row.get(6)?,
                    domain: row.get(7)?,
                    stage: row.get(8)?,
                })
            })
            .map_err(|e| format!("查询屏幕时间会话失败：{e}"))?;

        let mut out = Vec::new();
        for item in iter {
            if let Ok(r) = item {
                if r.end_ms > r.start_ms {
                    out.push(r);
                }
            }
        }
        Ok(out)
    }

    fn aggregate_day_blocks(
        &mut self,
        date: NaiveDate,
        day_start_ms: i64,
        day_end_ms: i64,
        bucket_mins: u16,
        rows: &[RawSessionRow],
    ) -> ScreenTimeDayData {
        let bucket_ms = (bucket_mins as i64) * 60_000;
        let bucket_count = (1440usize + bucket_mins as usize - 1) / bucket_mins as usize;

        #[derive(Default)]
        struct AppAcc {
            app_id: i64,
            exe_key: String,
            display_name: String,
            icon_rel: Option<String>,
            cat_ms: HashMap<String, i64>,
            duration_ms: i64,
            domains: HashMap<String, i64>,
        }

        #[derive(Default)]
        struct BucketAcc {
            active_ms: i64,
            cat_ms: HashMap<String, (String, u32, i64)>,
            apps: HashMap<String, AppAcc>,
        }

        let mut buckets: Vec<BucketAcc> = (0..bucket_count).map(|_| BucketAcc::default()).collect();
        let mut day_cat_totals: HashMap<String, (String, u32, i64)> = HashMap::new();
        let mut day_total_ms: i64 = 0;

        for r in rows {
            let s = r.start_ms.max(day_start_ms);
            let e = r.end_ms.min(day_end_ms);
            if e <= s {
                continue;
            }
            let meta = self
                .classifier
                .classify(&r.exe_key, r.domain.as_deref(), &r.raw_title, &r.stage)
                .clone();

            let total_seg = e - s;
            day_total_ms += total_seg;
            day_cat_totals
                .entry(meta.id.clone())
                .or_insert_with(|| (meta.name.clone(), meta.color_hex, 0))
                .2 += total_seg;

            let first_b = ((s - day_start_ms) / bucket_ms).clamp(0, bucket_count as i64 - 1) as usize;
            let last_b = (((e - 1) - day_start_ms) / bucket_ms).clamp(0, bucket_count as i64 - 1) as usize;

            let app_key = if !r.exe_key.is_empty() {
                r.exe_key.to_ascii_lowercase()
            } else {
                r.display_name.to_ascii_lowercase()
            };

            for b_idx in first_b..=last_b {
                let b_s = day_start_ms + (b_idx as i64) * bucket_ms;
                let b_e = (b_s + bucket_ms).min(day_end_ms);
                let ov = e.min(b_e) - s.max(b_s);
                if ov <= 0 {
                    continue;
                }
                let b = &mut buckets[b_idx];
                b.active_ms += ov;
                b.cat_ms
                    .entry(meta.id.clone())
                    .or_insert_with(|| (meta.name.clone(), meta.color_hex, 0))
                    .2 += ov;

                let app_acc = b.apps.entry(app_key.clone()).or_insert_with(|| AppAcc {
                    app_id: r.app_id,
                    exe_key: r.exe_key.clone(),
                    display_name: r.display_name.clone(),
                    icon_rel: r.icon_rel_path.clone(),
                    cat_ms: HashMap::new(),
                    duration_ms: 0,
                    domains: HashMap::new(),
                });
                if app_acc.icon_rel.is_none() && r.icon_rel_path.is_some() {
                    app_acc.icon_rel = r.icon_rel_path.clone();
                }
                app_acc.duration_ms += ov;
                *app_acc.cat_ms.entry(meta.id.clone()).or_insert(0) += ov;
                if let Some(dom) = r.domain.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                    *app_acc.domains.entry(dom.to_string()).or_insert(0) += ov;
                }
            }
        }

        // 过滤极短幽灵噪点桶（如 15m 桶至少活跃 30s，5m 桶至少 15s）
        let min_bucket_active_ms = match bucket_mins {
            0..=5 => 15_000,
            6..=15 => 30_000,
            16..=30 => 45_000,
            _ => 60_000,
        };

        // 决定每个桶的主导分类，并将连续同主导分类的桶合并成整洁 Hindsight 大块
        struct PendingBlock {
            start_b: usize,
            end_b: usize, // inclusive
            dom_id: String,
            dom_name: String,
            dom_color: u32,
            active_ms: i64,
            cat_ms: HashMap<String, (String, u32, i64)>,
            apps: HashMap<String, AppAcc>,
        }

        let mut merged: Vec<PendingBlock> = Vec::new();
        for (b_idx, b) in buckets.into_iter().enumerate() {
            if b.active_ms < min_bucket_active_ms {
                continue;
            }
            let Some((dom_id, (dom_name, dom_color, _))) = b
                .cat_ms
                .iter()
                .max_by_key(|(_, (_, _, ms))| *ms)
                .map(|(id, v)| (id.clone(), v.clone()))
            else {
                continue;
            };

            let can_merge = merged
                .last()
                .is_some_and(|prev| prev.end_b + 1 == b_idx && prev.dom_id == dom_id);

            if can_merge {
                let prev = merged.last_mut().unwrap();
                prev.end_b = b_idx;
                prev.active_ms += b.active_ms;
                for (cid, (cname, ccol, cms)) in b.cat_ms {
                    prev.cat_ms
                        .entry(cid)
                        .or_insert_with(|| (cname, ccol, 0))
                        .2 += cms;
                }
                for (akey, aacc) in b.apps {
                    let target = prev.apps.entry(akey).or_insert_with(|| AppAcc {
                        app_id: aacc.app_id,
                        exe_key: aacc.exe_key.clone(),
                        display_name: aacc.display_name.clone(),
                        icon_rel: aacc.icon_rel.clone(),
                        cat_ms: HashMap::new(),
                        duration_ms: 0,
                        domains: HashMap::new(),
                    });
                    if target.icon_rel.is_none() && aacc.icon_rel.is_some() {
                        target.icon_rel = aacc.icon_rel;
                    }
                    target.duration_ms += aacc.duration_ms;
                    for (cid, cms) in aacc.cat_ms {
                        *target.cat_ms.entry(cid).or_insert(0) += cms;
                    }
                    for (dom, dms) in aacc.domains {
                        *target.domains.entry(dom).or_insert(0) += dms;
                    }
                }
            } else {
                merged.push(PendingBlock {
                    start_b: b_idx,
                    end_b: b_idx,
                    dom_id,
                    dom_name,
                    dom_color,
                    active_ms: b.active_ms,
                    cat_ms: b.cat_ms,
                    apps: b.apps,
                });
            }
        }

        let mut blocks = Vec::with_capacity(merged.len());
        for mb in merged {
            let start_min = ((mb.start_b as u16) * bucket_mins).min(1440);
            let end_min = (((mb.end_b + 1) as u16) * bucket_mins).min(1440);
            let mut categories: Vec<CategoryShare> = mb
                .cat_ms
                .into_iter()
                .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                    category_id,
                    name,
                    color_hex,
                    duration_ms,
                })
                .collect();
            categories.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));

            let mut apps: Vec<AppUsage> = Vec::with_capacity(mb.apps.len());
            for (_, aacc) in mb.apps {
                if aacc.duration_ms < 1_000 {
                    continue;
                }
                let best_cat_id = aacc
                    .cat_ms
                    .iter()
                    .max_by_key(|(_, ms)| *ms)
                    .map(|(id, _)| id.clone())
                    .unwrap_or_else(|| mb.dom_id.clone());
                let (cat_name, cat_color) = self
                    .classifier
                    .cats
                    .get(&best_cat_id)
                    .map(|m| (m.name.clone(), m.color_hex))
                    .unwrap_or_else(|| (mb.dom_name.clone(), mb.dom_color));
                let icon_path = self.resolve_icon(aacc.icon_rel.as_deref());
                let mut domains: Vec<DomainUsage> = aacc
                    .domains
                    .into_iter()
                    .filter(|(_, ms)| *ms >= 1_000)
                    .map(|(domain, duration_ms)| DomainUsage {
                        domain,
                        duration_ms,
                    })
                    .collect();
                domains.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));
                let browser = is_browser_exe(&aacc.exe_key);
                apps.push(AppUsage {
                    app_id: aacc.app_id,
                    exe_key: aacc.exe_key,
                    display_name: aacc.display_name,
                    icon_path,
                    category_id: best_cat_id,
                    category_name: cat_name,
                    category_color: cat_color,
                    duration_ms: aacc.duration_ms,
                    is_browser: browser,
                    domains,
                });
            }
            apps.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));

            blocks.push(ScreenTimeBlock {
                date,
                start_min,
                end_min,
                dominant_cat_id: mb.dom_id,
                dominant_cat_name: mb.dom_name,
                dominant_color: mb.dom_color,
                active_ms: mb.active_ms,
                categories,
                apps,
            });
        }

        let mut day_categories: Vec<CategoryShare> = day_cat_totals
            .into_iter()
            .map(|(category_id, (name, color_hex, duration_ms))| CategoryShare {
                category_id,
                name,
                color_hex,
                duration_ms,
            })
            .collect();
        day_categories.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));

        ScreenTimeDayData {
            date,
            total_active_ms: day_total_ms,
            categories: day_categories,
            blocks,
        }
    }
}

pub fn normalize_bucket_mins(mins: u16) -> u16 {
    match mins {
        0..=7 => 5,
        8..=22 => 15,
        23..=45 => 30,
        _ => 60,
    }
}

fn local_day_start_ms(date: NaiveDate) -> i64 {
    let naive = date.and_hms_opt(0, 0, 0).expect("valid midnight");
    Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_mock_clipflow_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("day0_st_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let db_path = dir.join("chenocr.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE sr_apps (
                 id INTEGER PRIMARY KEY,
                 exe_key TEXT NOT NULL,
                 display_name TEXT NOT NULL,
                 icon_rel_path TEXT,
                 default_stage TEXT NOT NULL DEFAULT 'browse'
             );
             CREATE TABLE sr_title_dict (
                 id INTEGER PRIMARY KEY,
                 app_id INTEGER NOT NULL,
                 raw_title TEXT NOT NULL,
                 subwindow_name TEXT NOT NULL,
                 domain TEXT
             );
             CREATE TABLE sr_sessions (
                 id INTEGER PRIMARY KEY,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL,
                 app_id INTEGER,
                 title_id INTEGER,
                 stage TEXT NOT NULL,
                 source TEXT NOT NULL DEFAULT 'auto'
             );",
        )
        .unwrap();

        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let d0 = local_day_start_ms(day);

        conn.execute(
            "INSERT INTO sr_apps (id, exe_key, display_name, icon_rel_path, default_stage) VALUES
             (1, 'code.exe', 'VS Code', NULL, 'flow'),
             (2, 'chrome.exe', 'Chrome', NULL, 'browse'),
             (3, 'claude.exe', 'Claude', NULL, 'flow')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sr_title_dict (id, app_id, raw_title, subwindow_name, domain) VALUES
             (1, 2, 'X - Home', 'X - Home', 'x.com'),
             (2, 2, 'Claude AI', 'Claude AI', 'claude.ai'),
             (3, 1, 'day0 - VS Code', 'day0', NULL)",
            [],
        )
        .unwrap();

        // 10:00–10:30：连续两个 15m 桶均以 VS Code（development）为主，中间夹杂 1m Chrome，应合并为一个 10:00–10:30 块
        // 10:30–10:45：Chrome 刷 x.com（browsing），应独立切分为第二块
        // 11:00–12:00：away 段，必须过滤不计入活跃时长
        conn.execute(
            "INSERT INTO sr_sessions (start_ms, end_ms, app_id, title_id, stage, source) VALUES
             (?1, ?2, 1, 3, 'flow', 'auto'),
             (?3, ?4, 2, 1, 'browse', 'auto'),
             (?5, ?6, 1, 3, 'flow', 'auto'),
             (?7, ?8, 2, 1, 'browse', 'auto'),
             (?9, ?10, 1, 3, 'away', 'away')",
            params![
                d0 + 10 * 3_600_000,
                d0 + 10 * 3_600_000 + 14 * 60_000,
                d0 + 10 * 3_600_000 + 14 * 60_000,
                d0 + 10 * 3_600_000 + 15 * 60_000,
                d0 + 10 * 3_600_000 + 15 * 60_000,
                d0 + 10 * 3_600_000 + 30 * 60_000,
                d0 + 10 * 3_600_000 + 30 * 60_000,
                d0 + 10 * 3_600_000 + 44 * 60_000,
                d0 + 11 * 3_600_000,
                d0 + 12 * 3_600_000,
            ],
        )
        .unwrap();

        std::fs::write(
            dir.join("categories.json"),
            r##"{
              "version": 1,
              "categories": [
                {"id": "development", "name": "开发编程", "color": "#4c7df0"},
                {"id": "browsing", "name": "网页浏览", "color": "#46a6b8"},
                {"id": "ai", "name": "AI 助手", "color": "#9478e6"}
              ],
              "rules": [
                {"exe": "Code.exe", "category_id": "development"},
                {"domain": "claude.ai", "category_id": "ai"},
                {"exe": "chrome.exe", "category_id": "browsing"}
              ]
            }"##,
        )
        .unwrap();

        dir
    }

    #[test]
    fn buckets_merge_consecutive_dominant_categories_and_exclude_away() {
        let dir = setup_mock_clipflow_dir("bucket_merge");
        let day = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();

        let mut reader = ClipFlowScreenTimeReader::open(dir.clone(), AppLang::Zh).unwrap();
        let days = reader.query_range_days(day, day, 15).unwrap();
        assert_eq!(days.len(), 1);
        let d = &days[0];
        // 14m + 1m + 15m + 14m = 44m（11:00–12:00 away 被排除）
        assert_eq!(d.total_active_ms, 44 * 60_000);
        assert_eq!(d.blocks.len(), 2);

        // 第一块：10:00–10:30 合并为单一 development 块，包含 VS Code 29m + Chrome 1m
        let b0 = &d.blocks[0];
        assert_eq!((b0.start_min, b0.end_min), (600, 630));
        assert_eq!(b0.dominant_cat_id, "development");
        assert_eq!(b0.active_ms, 30 * 60_000);
        assert_eq!(b0.apps[0].display_name, "VS Code");

        // 第二块：10:30–10:45 browsing，浏览器下方带有 x.com 子域名明细
        let b1 = &d.blocks[1];
        assert_eq!((b1.start_min, b1.end_min), (630, 645));
        assert_eq!(b1.dominant_cat_id, "browsing");
        assert!(b1.apps[0].is_browser);
        assert_eq!(b1.apps[0].domains[0].domain, "x.com");

        // 高速每日分类汇总应与分桶总时长完全一致
        let summaries = reader.query_daily_summaries(day, day).unwrap();
        assert_eq!(summaries[&day].total_active_ms, 44 * 60_000);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
