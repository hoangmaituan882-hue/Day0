use std::path::PathBuf;

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{Connection, params};

use crate::model::{AppPrefs, CalendarColor, CalendarEvent, Recurrence, TodoItem};

pub struct Day0Store {
    conn: Connection,
}

impl Day0Store {
    pub fn open() -> Result<Self, String> {
        Self::open_at(db_path())
    }

    pub fn open_at(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(&path).map_err(|e| format!("打开数据库失败：{e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS events (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 notes TEXT NOT NULL DEFAULT '',
                 start_date TEXT NOT NULL,
                 end_date TEXT NOT NULL,
                 all_day INTEGER NOT NULL DEFAULT 0,
                 start_min INTEGER NOT NULL DEFAULT 540,
                 end_min INTEGER NOT NULL DEFAULT 600,
                 color TEXT NOT NULL DEFAULT 'mint',
                 recurrence TEXT NOT NULL DEFAULT 'none',
                 todo_id TEXT,
                 completed INTEGER NOT NULL DEFAULT 0,
                 secondary INTEGER NOT NULL DEFAULT 0,
                 icon TEXT
             );
             CREATE TABLE IF NOT EXISTS todos (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 notes TEXT NOT NULL DEFAULT '',
                 due_date TEXT,
                 priority INTEGER NOT NULL DEFAULT 0,
                 color TEXT NOT NULL DEFAULT 'amber',
                 completed INTEGER NOT NULL DEFAULT 0,
                 scheduled_event_id TEXT,
                 created_at_ms INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS kv (
                 k TEXT PRIMARY KEY,
                 v TEXT NOT NULL
             );",
        )
        .map_err(|e| format!("初始化表结构失败：{e}"))?;

        // 幂等补齐旧数据库缺失的 icon 列，完全向后兼容既有用户数据
        let _ = conn.execute("ALTER TABLE events ADD COLUMN icon TEXT", []);

        let store = Self { conn };
        store.seed_if_first_run();
        Ok(store)
    }

    fn seed_if_first_run(&self) {
        let seeded: Option<String> = self
            .conn
            .query_row("SELECT v FROM kv WHERE k = 'seeded_v1'", [], |r| r.get(0))
            .ok();
        if seeded.is_some() {
            return;
        }
        let today = Local::now().date_naive();
        let d = |offset: i64| today + Duration::days(offset);
        let mk = |id: &str,
                  title: &str,
                  notes: &str,
                  start_date: NaiveDate,
                  end_date: NaiveDate,
                  all_day: bool,
                  start_min: u16,
                  end_min: u16,
                  color: CalendarColor,
                  recurrence: Recurrence,
                  secondary: bool| CalendarEvent {
            id: id.to_string(),
            title: title.to_string(),
            notes: notes.to_string(),
            start_date,
            end_date,
            all_day,
            start_min,
            end_min,
            color,
            recurrence,
            todo_id: None,
            completed: false,
            secondary,
            icon: None,
        };

        // 首次启动种入参考图同款清爽节奏的一周示例（用户可自由修改或删除）
        let samples = vec![
            mk("ev-allday-1", "项目里程碑截止", "", d(1), d(1), true, 0, 0, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-allday-2", "节日聚会", "", d(3), d(3), true, 0, 0, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-allday-3", "周末短途滑雪", "", d(4), d(5), true, 0, 0, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-allday-4", "冬季假期", "", d(7), d(10), true, 0, 0, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-run", "晨跑 5km", "保持轻松有氧配速", d(0), d(0), false, 6 * 60 + 30, 7 * 60, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-run-2", "晨跑 5km", "", d(2), d(2), false, 6 * 60 + 30, 7 * 60, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-run-3", "晨跑 5km", "", d(7), d(7), false, 6 * 60 + 30, 7 * 60, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-yoga", "晨间拉伸与瑜伽", "", d(1), d(1), false, 7 * 60, 8 * 60, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-standup", "团队每日站会", "同步核心进度与阻塞项", d(0), d(0), false, 9 * 60 + 30, 10 * 60, CalendarColor::Mint, Recurrence::Weekdays, false),
            mk("ev-proposal", "客户方案评审", "", d(1), d(1), false, 10 * 60 + 30, 11 * 60 + 30, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-roadmap", "产品路线图对齐", "", d(3), d(3), false, 10 * 60, 11 * 60, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-retro", "迭代复盘会", "", d(2), d(2), false, 13 * 60 + 30, 15 * 60, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-deliver", "最终交付版本检查", "确认发行说明与安装包校验", d(1), d(1), false, 15 * 60, 17 * 60, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-dentist", "牙科复诊", "", d(1), d(1), false, 17 * 60, 18 * 60, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-gym", "力量训练", "", d(0), d(0), false, 19 * 60, 20 * 60, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-dinner", "好友晚餐聚会", "", d(2), d(2), false, 18 * 60, 20 * 60 + 30, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-lunch", "家庭午餐", "", d(3), d(3), false, 12 * 60, 15 * 60, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-soccer", "周末足球练习", "", d(4), d(4), false, 10 * 60, 11 * 60, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-ski-pm", "午后滑雪场次", "", d(4), d(4), false, 12 * 60, 16 * 60 + 30, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-coffee", "山顶咖啡小憩", "", d(4), d(4), false, 13 * 60 + 30, 14 * 60 + 30, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-swim", "游泳热身", "", d(5), d(5), false, 9 * 60 + 30, 10 * 60 + 30, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-visit", "探望家人", "", d(5), d(5), false, 11 * 60, 14 * 60, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-return", "返程整理与复盘", "", d(5), d(5), false, 15 * 60, 17 * 60 + 30, CalendarColor::Mint, Recurrence::None, false),
            mk("ev-brunch", "早午餐碰头", "", d(6), d(6), false, 11 * 60 + 30, 13 * 60 + 30, CalendarColor::Lavender, Recurrence::None, false),
            mk("ev-hangout", "年末小结", "", d(6), d(6), false, 17 * 60, 17 * 60 + 30, CalendarColor::Amber, Recurrence::None, false),
            mk("ev-sec-1", "邮件与工单清理", "", d(7), d(7), false, 9 * 60 + 30, 10 * 60 + 45, CalendarColor::Slate, Recurrence::None, true),
            mk("ev-sec-2", "文档归档同步", "", d(7), d(7), false, 10 * 60 + 45, 12 * 60, CalendarColor::Slate, Recurrence::None, true),
        ];
        for ev in &samples {
            let _ = self.upsert_event(ev);
        }

        let now_ms = Local::now().timestamp_millis();
        let todos = vec![
            TodoItem {
                id: "todo-1".into(),
                title: "整理本周关键交付清单".into(),
                notes: "同步到插件商店发布日志".into(),
                due_date: Some(today),
                priority: 2,
                color: CalendarColor::Amber,
                completed: false,
                scheduled_event_id: None,
                created_at_ms: now_ms,
            },
            TodoItem {
                id: "todo-2".into(),
                title: "预约下周体检时间".into(),
                notes: String::new(),
                due_date: Some(d(1)),
                priority: 1,
                color: CalendarColor::Mint,
                completed: false,
                scheduled_event_id: None,
                created_at_ms: now_ms + 1,
            },
            TodoItem {
                id: "todo-3".into(),
                title: "采购周末出行装备".into(),
                notes: String::new(),
                due_date: Some(d(3)),
                priority: 0,
                color: CalendarColor::Lavender,
                completed: false,
                scheduled_event_id: None,
                created_at_ms: now_ms + 2,
            },
            TodoItem {
                id: "todo-4".into(),
                title: "备份本周项目配置".into(),
                notes: String::new(),
                due_date: Some(today),
                priority: 0,
                color: CalendarColor::Sky,
                completed: true,
                scheduled_event_id: None,
                created_at_ms: now_ms + 3,
            },
        ];
        for t in &todos {
            let _ = self.upsert_todo(t);
        }

        let _ = self
            .conn
            .execute("INSERT OR REPLACE INTO kv (k, v) VALUES ('seeded_v1', '1')", []);
    }

    pub fn load_events(&self) -> Vec<CalendarEvent> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon
             FROM events ORDER BY start_date ASC, start_min ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |r| {
            let sd: String = r.get(3)?;
            let ed: String = r.get(4)?;
            let fallback = Local::now().date_naive();
            let start_date = NaiveDate::parse_from_str(&sd, "%Y-%m-%d").unwrap_or(fallback);
            let end_date = NaiveDate::parse_from_str(&ed, "%Y-%m-%d").unwrap_or(start_date);
            let color_s: String = r.get(8)?;
            let rec_s: String = r.get(9)?;
            Ok(CalendarEvent {
                id: r.get(0)?,
                title: r.get(1)?,
                notes: r.get(2)?,
                start_date,
                end_date,
                all_day: r.get::<_, i64>(5)? != 0,
                start_min: r.get::<_, u16>(6)?,
                end_min: r.get::<_, u16>(7)?,
                color: CalendarColor::from_str(&color_s),
                recurrence: Recurrence::from_str(&rec_s),
                todo_id: r.get(10)?,
                completed: r.get::<_, i64>(11)? != 0,
                secondary: r.get::<_, i64>(12)? != 0,
                icon: r.get::<_, Option<String>>(13).unwrap_or(None),
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.flatten().collect()
    }

    pub fn upsert_event(&self, ev: &CalendarEvent) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO events
                 (id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    ev.id,
                    ev.title,
                    ev.notes,
                    ev.start_date.format("%Y-%m-%d").to_string(),
                    ev.end_date.format("%Y-%m-%d").to_string(),
                    i64::from(ev.all_day),
                    ev.start_min,
                    ev.end_min,
                    ev.color.as_str(),
                    ev.recurrence.as_str(),
                    ev.todo_id,
                    i64::from(ev.completed),
                    i64::from(ev.secondary),
                    ev.icon,
                ],
            )
            .map_err(|e| format!("保存日程失败：{e}"))?;
        Ok(())
    }

    pub fn delete_event(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM events WHERE id = ?1", params![id])
            .map_err(|e| format!("删除日程失败：{e}"))?;
        Ok(())
    }

    pub fn load_todos(&self) -> Vec<TodoItem> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, title, notes, due_date, priority, color, completed, scheduled_event_id, created_at_ms
             FROM todos ORDER BY completed ASC, priority DESC, created_at_ms DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = match stmt.query_map([], |r| {
            let due_s: Option<String> = r.get(3)?;
            let due_date = due_s
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let color_s: String = r.get(5)?;
            Ok(TodoItem {
                id: r.get(0)?,
                title: r.get(1)?,
                notes: r.get(2)?,
                due_date,
                priority: r.get::<_, u8>(4)?,
                color: CalendarColor::from_str(&color_s),
                completed: r.get::<_, i64>(6)? != 0,
                scheduled_event_id: r.get(7)?,
                created_at_ms: r.get(8)?,
            })
        }) {
            Ok(r) => r,
            Err(_) => return Vec::new(),
        };
        rows.flatten().collect()
    }

    pub fn upsert_todo(&self, todo: &TodoItem) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO todos
                 (id, title, notes, due_date, priority, color, completed, scheduled_event_id, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    todo.id,
                    todo.title,
                    todo.notes,
                    todo.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                    todo.priority,
                    todo.color.as_str(),
                    i64::from(todo.completed),
                    todo.scheduled_event_id,
                    todo.created_at_ms,
                ],
            )
            .map_err(|e| format!("保存待办失败：{e}"))?;
        Ok(())
    }

    pub fn delete_todo(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM todos WHERE id = ?1", params![id])
            .map_err(|e| format!("删除待办失败：{e}"))?;
        Ok(())
    }

    pub fn load_prefs(&self) -> AppPrefs {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT v FROM kv WHERE k = 'prefs'", [], |r| r.get(0))
            .ok();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_prefs(&self, prefs: &AppPrefs) {
        if let Ok(json) = serde_json::to_string(prefs) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES ('prefs', ?1)",
                params![json],
            );
        }
    }
}

pub fn db_file_path() -> PathBuf {
    db_path()
}

fn db_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("DAY0_DATA_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join("day0.db");
    }
    // 绿色便携优先：仅当程序同级已存在便携标记或现存 day0.db 时使用同级目录，
    // 插件托管目录（含 manifest.json 但无便携标记）统一落至 %APPDATA%\Day0\day0.db，
    // 确保独立运行与 ClipFlow 插件升级/卸载间日程数据 100% 互通且零丢失。
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable").is_file() || dir.join("day0.db").is_file() {
                return dir.join("day0.db");
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Day0").join("day0.db");
    }
    PathBuf::from("day0.db")
}
