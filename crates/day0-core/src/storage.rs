use std::path::{Path, PathBuf};

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{Connection, params};

use crate::backup::{BackupConfig, BackupEnvelope, RestoreMode};
use crate::google_cal::GoogleCalendarConfig;
use crate::icloud_cal::ICloudCalendarConfig;
use crate::model::{AppPrefs, CalendarColor, CalendarEvent, PrepKind, Recurrence, TodoItem};

pub struct Day0Store {
    conn: Connection,
    path: PathBuf,
}

impl Day0Store {
    pub fn open() -> Result<Self, String> {
        Self::open_at(db_path())
    }

    pub fn db_path(&self) -> &Path {
        &self.path
    }

    pub fn open_at(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(&path).map_err(|e| format!("打开数据库失败：{e}"))?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")
            .map_err(|e| format!("设置数据库等待超时失败：{e}"))?;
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
                 icon TEXT,
                 solid_accent INTEGER NOT NULL DEFAULT 0,
                 prep_mins INTEGER NOT NULL DEFAULT 0,
                 prep_kind TEXT NOT NULL DEFAULT 'none',
                 striped INTEGER NOT NULL DEFAULT 0,
                 external_source TEXT,
                 external_id TEXT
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

        // 幂等补齐旧数据库缺失列，仅忽略 duplicate column，避免吞掉锁冲突等异常
        add_column_if_missing(&conn, "ALTER TABLE events ADD COLUMN icon TEXT")?;
        add_column_if_missing(
            &conn,
            "ALTER TABLE events ADD COLUMN solid_accent INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(
            &conn,
            "ALTER TABLE events ADD COLUMN prep_mins INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(
            &conn,
            "ALTER TABLE events ADD COLUMN prep_kind TEXT NOT NULL DEFAULT 'none'",
        )?;
        add_column_if_missing(
            &conn,
            "ALTER TABLE events ADD COLUMN striped INTEGER NOT NULL DEFAULT 0",
        )?;
        add_column_if_missing(&conn, "ALTER TABLE events ADD COLUMN external_source TEXT")?;
        add_column_if_missing(&conn, "ALTER TABLE events ADD COLUMN external_id TEXT")?;

        let mut store = Self { conn, path };
        store.seed_if_first_run()?;
        Ok(store)
    }

    fn seed_if_first_run(&mut self) -> Result<(), String> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| format!("开启初始化事务失败：{e}"))?;
        let seeded: bool = match tx.query_row("SELECT v FROM kv WHERE k = 'seeded_v1'", [], |r| {
            r.get::<_, String>(0)
        }) {
            Ok(_) => true,
            Err(rusqlite::Error::QueryReturnedNoRows) => false,
            Err(e) => return Err(format!("读取初始化状态失败：{e}")),
        };
        if seeded {
            return Ok(());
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
            solid_accent: false,
            prep_mins: 0,
            prep_kind: PrepKind::None,
            striped: false,
            external_source: None,
            external_id: None,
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
            tx.execute(
                "INSERT OR REPLACE INTO events
                 (id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon, solid_accent, prep_mins, prep_kind, striped, external_source, external_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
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
                    i64::from(ev.solid_accent),
                    ev.prep_mins,
                    ev.prep_kind.as_str(),
                    i64::from(ev.striped),
                    ev.external_source,
                    ev.external_id,
                ],
            )
            .map_err(|e| format!("初始化示例日程失败：{e}"))?;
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
            tx.execute(
                "INSERT OR REPLACE INTO todos
                 (id, title, notes, due_date, priority, color, completed, scheduled_event_id, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    t.id,
                    t.title,
                    t.notes,
                    t.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                    t.priority,
                    t.color.as_str(),
                    i64::from(t.completed),
                    t.scheduled_event_id,
                    t.created_at_ms,
                ],
            )
            .map_err(|e| format!("初始化示例待办失败：{e}"))?;
        }

        tx.execute(
            "INSERT OR REPLACE INTO kv (k, v) VALUES ('seeded_v1', '1')",
            [],
        )
        .map_err(|e| format!("写入初始化标记失败：{e}"))?;
        tx.commit().map_err(|e| format!("提交初始化事务失败：{e}"))?;
        Ok(())
    }

    pub fn load_events(&self) -> Vec<CalendarEvent> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon, solid_accent, prep_mins, prep_kind, striped, external_source, external_id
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
            let prep_s: String = r.get::<_, String>(16).unwrap_or_default();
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
                solid_accent: r.get::<_, i64>(14).unwrap_or(0) != 0,
                prep_mins: r.get::<_, u16>(15).unwrap_or(0),
                prep_kind: PrepKind::from_str(&prep_s),
                striped: r.get::<_, i64>(17).unwrap_or(0) != 0,
                external_source: r.get::<_, Option<String>>(18).unwrap_or(None),
                external_id: r.get::<_, Option<String>>(19).unwrap_or(None),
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
                 (id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon, solid_accent, prep_mins, prep_kind, striped, external_source, external_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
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
                    i64::from(ev.solid_accent),
                    ev.prep_mins,
                    ev.prep_kind.as_str(),
                    i64::from(ev.striped),
                    ev.external_source,
                    ev.external_id,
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

    pub fn load_google_config(&self) -> GoogleCalendarConfig {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT v FROM kv WHERE k = 'google_cal_cfg'", [], |r| {
                r.get(0)
            })
            .ok();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_google_config(&self, cfg: &GoogleCalendarConfig) {
        if let Ok(json) = serde_json::to_string(cfg) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES ('google_cal_cfg', ?1)",
                params![json],
            );
        }
    }

    pub fn load_icloud_config(&self) -> ICloudCalendarConfig {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT v FROM kv WHERE k = 'icloud_cal_cfg'",
                [],
                |r| r.get(0),
            )
            .ok();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_icloud_config(&self, cfg: &ICloudCalendarConfig) {
        if let Ok(json) = serde_json::to_string(cfg) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES ('icloud_cal_cfg', ?1)",
                params![json],
            );
        }
    }

    pub fn load_backup_config(&self) -> BackupConfig {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT v FROM kv WHERE k = 'backup_cfg'", [], |r| r.get(0))
            .ok();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_backup_config(&self, cfg: &BackupConfig) {
        if let Ok(json) = serde_json::to_string(cfg) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES ('backup_cfg', ?1)",
                params![json],
            );
        }
    }

    /// 以单事务原子恢复 `.day0backup` 快照（支持 `Merge` 合并与 `Replace` 整库回滚），
    /// 绝不触碰本机的 Google/iCloud/Backup 服务器凭据配置。
    pub fn apply_backup_restore(
        &mut self,
        env: &BackupEnvelope,
        mode: RestoreMode,
    ) -> Result<(usize, usize), String> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| format!("开启恢复事务失败：{e}"))?;

        if mode == RestoreMode::Replace {
            tx.execute("DELETE FROM events", [])
                .map_err(|e| format!("清空旧日程失败：{e}"))?;
            tx.execute("DELETE FROM todos", [])
                .map_err(|e| format!("清空旧待办失败：{e}"))?;
        }

        let mut ev_count = 0usize;
        for ev in &env.data.events {
            tx.execute(
                "INSERT OR REPLACE INTO events
                 (id, title, notes, start_date, end_date, all_day, start_min, end_min,
                  color, recurrence, todo_id, completed, secondary, icon, solid_accent,
                  prep_mins, prep_kind, striped, external_source, external_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
                params![
                    ev.id,
                    ev.title,
                    ev.notes,
                    ev.start_date.format("%Y-%m-%d").to_string(),
                    ev.end_date.max(ev.start_date).format("%Y-%m-%d").to_string(),
                    i64::from(ev.all_day),
                    ev.start_min,
                    ev.end_min,
                    ev.color.as_str(),
                    ev.recurrence.as_str(),
                    ev.todo_id,
                    i64::from(ev.completed),
                    i64::from(ev.secondary),
                    ev.icon,
                    i64::from(ev.solid_accent),
                    ev.prep_mins,
                    ev.prep_kind.as_str(),
                    i64::from(ev.striped),
                    ev.external_source,
                    ev.external_id,
                ],
            )
            .map_err(|e| format!("恢复日程失败：{e}"))?;
            ev_count += 1;
        }

        let mut td_count = 0usize;
        for todo in &env.data.todos {
            tx.execute(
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
            .map_err(|e| format!("恢复待办失败：{e}"))?;
            td_count += 1;
        }

        if mode == RestoreMode::Replace {
            // 保留本机专属的 ClipFlow 数据目录，不被跨机脱敏快照清空
            let existing_clipflow_dir = tx
                .query_row("SELECT v FROM kv WHERE k = 'prefs'", [], |r| {
                    r.get::<_, String>(0)
                })
                .ok()
                .and_then(|raw| serde_json::from_str::<AppPrefs>(&raw).ok())
                .and_then(|p| p.clipflow_data_dir);
            let mut restored_prefs = env.data.prefs.clone();
            if restored_prefs.clipflow_data_dir.is_none() {
                restored_prefs.clipflow_data_dir = existing_clipflow_dir;
            }
            if let Ok(json) = serde_json::to_string(&restored_prefs) {
                tx.execute(
                    "INSERT OR REPLACE INTO kv (k, v) VALUES ('prefs', ?1)",
                    params![json],
                )
                .map_err(|e| format!("恢复偏好失败：{e}"))?;
            }
        }

        tx.commit().map_err(|e| format!("提交恢复事务失败：{e}"))?;
        Ok((ev_count, td_count))
    }

    /// 使用 SQLite `VACUUM INTO` 将当前 WAL 数据库一致地导出为独立单文件快照（原子写入目标路径）。
    pub fn export_sqlite_snapshot(&self, target_db: &Path) -> Result<(), String> {
        if let Some(parent) = target_db.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败：{e}"))?;
            }
        }
        let fname = target_db
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("day0.db");
        let tmp = target_db.with_file_name(format!(".{fname}.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let tmp_str = tmp
            .to_str()
            .ok_or_else(|| "目标路径包含无效字符".to_string())?;
        self.conn
            .execute("VACUUM INTO ?1", params![tmp_str])
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("导出数据库快照失败：{e}")
            })?;
        std::fs::rename(&tmp, target_db).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("写入目标数据库失败：{e}")
        })?;
        Ok(())
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StoragePathPointer {
    data_dir: String,
}

/// 返回引导指针文件 `storage_path.json` 的固定路径（用于记住用户自定义的本地数据目录）。
fn bootstrap_pointer_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable").is_file() {
                return dir.join("storage_path.json");
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Day0").join("storage_path.json");
    }
    PathBuf::from("storage_path.json")
}

/// 返回默认数据目录（不含环境变量与自定义目录覆写）。
pub fn default_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable").is_file() || dir.join("day0.db").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Day0");
    }
    PathBuf::from(".")
}

/// 若设置了 `DAY0_DATA_DIR` 环境变量则返回该强制覆写目录。
pub fn env_data_dir_override() -> Option<PathBuf> {
    std::env::var_os("DAY0_DATA_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// 探测目标目录是否可创建且具备真实写入权限（避免选中只读系统目录后静默失败）。
pub fn verify_dir_writable(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("无法访问目录：{e}"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(
        ".day0-write-probe-{}-{nanos}.tmp",
        std::process::id(),
    ));
    std::fs::write(&probe, b"ok").map_err(|e| format!("目录不可写：{e}"))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// 读取用户自定义的本地数据目录（未设置时返回 `None`）。
pub fn custom_data_dir() -> Option<PathBuf> {
    let raw = std::fs::read_to_string(bootstrap_pointer_path()).ok()?;
    let ptr: StoragePathPointer = serde_json::from_str(&raw).ok()?;
    let trimmed = ptr.data_dir.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// 持久化或清除自定义本地数据目录指针。
pub fn set_custom_data_dir(dir: Option<&Path>) -> Result<(), String> {
    let ptr_path = bootstrap_pointer_path();
    match dir {
        None => {
            if ptr_path.exists() {
                std::fs::remove_file(&ptr_path).map_err(|e| format!("清除自定义目录失败：{e}"))?;
            }
            Ok(())
        }
        Some(d) => {
            let trimmed = d.to_string_lossy().trim().to_string();
            if trimmed.is_empty() {
                return Err("无效的数据目录路径".to_string());
            }
            std::fs::create_dir_all(d).map_err(|e| format!("无法访问目标目录：{e}"))?;
            if let Some(parent) = ptr_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("创建配置目录失败：{e}"))?;
                }
            }
            let json = serde_json::to_string_pretty(&StoragePathPointer { data_dir: trimmed })
                .map_err(|e| format!("编码目录配置失败：{e}"))?;
            let tmp = ptr_path.with_extension("json.tmp");
            std::fs::write(&tmp, json.as_bytes())
                .map_err(|e| format!("写入目录配置失败：{e}"))?;
            if let Err(err) = std::fs::rename(&tmp, &ptr_path) {
                let _ = std::fs::remove_file(&tmp);
                std::fs::write(&ptr_path, json.as_bytes())
                    .map_err(|e| format!("保存目录配置失败：{e}（{err}）"))?;
            }
            Ok(())
        }
    }
}

pub fn db_file_path() -> PathBuf {
    db_path()
}

fn add_column_if_missing(conn: &Connection, sql: &str) -> Result<(), String> {
    match conn.execute(sql, []) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(_, Some(ref msg)))
            if msg.to_ascii_lowercase().contains("duplicate column") =>
        {
            Ok(())
        }
        Err(e) if e.to_string().to_ascii_lowercase().contains("duplicate column") => Ok(()),
        Err(e) => Err(format!("数据库迁移失败：{e}")),
    }
}

fn db_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("DAY0_DATA_DIR").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir).join("day0.db");
    }
    if let Some(custom) = custom_data_dir() {
        return custom.join("day0.db");
    }
    default_data_dir().join("day0.db")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CardStyle;

    #[test]
    fn mixed_card_style_resolves_per_event_and_persists_solid_accent() {
        assert!(!CardStyle::Classic.is_solid_for(false));
        assert!(!CardStyle::Classic.is_solid_for(true));
        assert!(CardStyle::Solid.is_solid_for(false));
        assert!(CardStyle::Solid.is_solid_for(true));
        assert!(!CardStyle::Mixed.is_solid_for(false));
        assert!(CardStyle::Mixed.is_solid_for(true));
        assert_eq!(CardStyle::Mixed.resolve_for(false), CardStyle::Classic);
        assert_eq!(CardStyle::Mixed.resolve_for(true), CardStyle::Solid);

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "day0_test_mixed_{}_{}",
            std::process::id(),
            nanos
        ));
        let db = dir.join("day0.db");
        let store = Day0Store::open_at(&db).expect("open temp store");
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let ev = CalendarEvent {
            id: "ev-mixed-1".into(),
            title: "重点评审".into(),
            notes: String::new(),
            start_date: d,
            end_date: d,
            all_day: false,
            start_min: 10 * 60,
            end_min: 11 * 60,
            color: CalendarColor::Amber,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: true,
            prep_mins: 30,
            prep_kind: PrepKind::Bike,
            striped: true,
            external_source: None,
            external_id: None,
        };
        store.upsert_event(&ev).expect("upsert");
        let loaded = store.load_events();
        let found = loaded.iter().find(|e| e.id == "ev-mixed-1").expect("found");
        assert!(found.solid_accent);
        assert!(found.striped);
        assert_eq!(found.prep_mins, 30);
        assert_eq!(found.prep_kind, PrepKind::Bike);

        let mut prefs = store.load_prefs();
        prefs.card_style = CardStyle::Mixed;
        prefs.month_time_after_title = true;
        prefs.month_dark_days.insert(d);
        prefs.sharp_card_corners = true;
        prefs.card_time_at_bottom = true;
        prefs.weather_enabled = true;
        prefs.weather_city_name = "上海市".to_string();
        prefs.weather_location_key = "weathercn:101020100".to_string();
        prefs.day_icons.insert(d, "plane".to_string());
        store.save_prefs(&prefs);
        let reloaded = store.load_prefs();
        assert_eq!(reloaded.card_style, CardStyle::Mixed);
        assert!(reloaded.month_time_after_title);
        assert!(reloaded.month_dark_days.contains(&d));
        assert!(reloaded.sharp_card_corners);
        assert!(reloaded.card_time_at_bottom);
        assert_eq!(reloaded.card_radius(6.5), 0.0);
        assert!(reloaded.weather_enabled);
        assert_eq!(reloaded.weather_city_name, "上海市");
        assert_eq!(reloaded.day_icons.get(&d).map(String::as_str), Some("plane"));

        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_column_if_missing_only_ignores_duplicate_column() {
        let conn = Connection::open_in_memory().expect("open mem db");
        conn.execute("CREATE TABLE t (id TEXT PRIMARY KEY)", [])
            .expect("create");
        add_column_if_missing(&conn, "ALTER TABLE t ADD COLUMN extra TEXT").expect("first add");
        add_column_if_missing(&conn, "ALTER TABLE t ADD COLUMN extra TEXT")
            .expect("duplicate ignored");
        let err = add_column_if_missing(&conn, "ALTER TABLE nonexistent ADD COLUMN x TEXT");
        assert!(err.is_err());
    }

    #[test]
    fn vacuum_into_exports_consistent_sqlite_snapshot() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "day0_test_vacuum_{}_{}",
            std::process::id(),
            nanos
        ));
        let src = dir.join("src").join("day0.db");
        let dst = dir.join("dst").join("day0.db");
        let store = Day0Store::open_at(&src).expect("open src");
        let mut cfg = store.load_backup_config();
        cfg.local_dir = "D:\\CustomBackups".to_string();
        store.save_backup_config(&cfg);
        store.export_sqlite_snapshot(&dst).expect("vacuum into");
        drop(store);

        let migrated = Day0Store::open_at(&dst).expect("open dst");
        assert_eq!(migrated.load_backup_config().local_dir, "D:\\CustomBackups");
        assert!(!migrated.load_events().is_empty());
        drop(migrated);

        // 验证 Replace 恢复会保留本机专属 clipflow_data_dir 且不触碰 backup_cfg
        let mut store2 = Day0Store::open_at(&dst).expect("reopen dst");
        let mut prefs = store2.load_prefs();
        prefs.clipflow_data_dir = Some("C:\\LocalClipFlow".to_string());
        store2.save_prefs(&prefs);

        let env = crate::backup::build_backup_envelope(&[], &[], &AppPrefs::default(), "OtherPC")
            .expect("build env");
        assert!(env.data.prefs.clipflow_data_dir.is_none());
        store2
            .apply_backup_restore(&env, RestoreMode::Replace)
            .expect("replace restore");
        assert_eq!(
            store2.load_prefs().clipflow_data_dir.as_deref(),
            Some("C:\\LocalClipFlow")
        );
        assert_eq!(store2.load_backup_config().local_dir, "D:\\CustomBackups");
        drop(store2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
