use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{Connection, params};

use crate::backup::{BackupConfig, BackupEnvelope, RestoreMode};
use crate::google_cal::GoogleCalendarConfig;
use crate::icloud_cal::ICloudCalendarConfig;
use crate::model::{AppPrefs, CalendarColor, CalendarEvent, PrepKind, Recurrence, TodoItem};

const SCHEMA_VERSION: i32 = 8;
const MAX_WRITE_BATCH: usize = 64;

const UPSERT_EVENT_SQL: &str = "INSERT OR REPLACE INTO events
    (id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon, solid_accent, prep_mins, prep_kind, striped, external_source, external_id)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)";

const UPSERT_TODO_SQL: &str = "INSERT OR REPLACE INTO todos
    (id, title, notes, due_date, priority, color, completed, scheduled_event_id, created_at_ms)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

enum DbWrite {
    UpsertEvent(CalendarEvent),
    DeleteEvent(String),
    ApplyEventBatch {
        upserts: Vec<CalendarEvent>,
        delete_ids: Vec<String>,
    },
    UpsertTodo(TodoItem),
    DeleteTodo(String),
    SaveKv {
        key: &'static str,
        json: String,
    },
}

enum DbCmd {
    Write(DbWrite),
    ShrinkMemory,
    LoadEvents(mpsc::SyncSender<Vec<CalendarEvent>>),
    LoadTodos(mpsc::SyncSender<Vec<TodoItem>>),
    LoadKv {
        key: &'static str,
        reply: mpsc::SyncSender<Option<String>>,
    },
    ApplyBackupRestore {
        env: Box<BackupEnvelope>,
        mode: RestoreMode,
        reply: mpsc::SyncSender<Result<(usize, usize), String>>,
    },
    ExportSnapshot {
        target_db: PathBuf,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    Flush(mpsc::SyncSender<()>),
}

pub struct Day0Store {
    tx: Option<mpsc::Sender<DbCmd>>,
    worker: Option<JoinHandle<()>>,
    path: PathBuf,
}

impl Drop for Day0Store {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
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
             PRAGMA cache_size = -512;
             PRAGMA temp_store = MEMORY;",
        )
        .map_err(|e| format!("配置数据库参数失败：{e}"))?;

        let user_version: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);

        if user_version < SCHEMA_VERSION {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS events (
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

            conn.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_events_dates ON events(start_date, end_date);
                 CREATE INDEX IF NOT EXISTS idx_events_external ON events(external_source, external_id);
                 CREATE INDEX IF NOT EXISTS idx_events_todo ON events(todo_id);
                 CREATE INDEX IF NOT EXISTS idx_todos_order ON todos(completed, priority DESC, created_at_ms DESC);
                 PRAGMA user_version = 8;",
            )
            .map_err(|e| format!("初始化索引与版本失败：{e}"))?;
        }

        let mut conn = conn;
        seed_if_first_run(&mut conn)?;

        let (tx, rx) = mpsc::channel::<DbCmd>();
        let worker = std::thread::Builder::new()
            .name("day0-db-writer".to_string())
            .spawn(move || db_worker_loop(conn, rx))
            .map_err(|e| format!("启动数据库写入线程失败：{e}"))?;

        Ok(Self {
            tx: Some(tx),
            worker: Some(worker),
            path,
        })
    }

    fn send_cmd(&self, cmd: DbCmd) -> Result<(), String> {
        self.tx
            .as_ref()
            .ok_or_else(|| "数据库写入线程已关闭".to_string())?
            .send(cmd)
            .map_err(|_| "数据库写入线程已断开".to_string())
    }

    fn send_write(&self, write: DbWrite) -> Result<(), String> {
        self.send_cmd(DbCmd::Write(write))
    }

    /// 等待所有已入队的异步写入完成持久化落盘。
    pub fn flush(&self) {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self.send_cmd(DbCmd::Flush(reply_tx)).is_ok() {
            let _ = reply_rx.recv();
        }
    }

    pub fn shrink_memory(&self) {
        let _ = self.send_cmd(DbCmd::ShrinkMemory);
    }

    pub fn load_events(&self) -> Vec<CalendarEvent> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self.send_cmd(DbCmd::LoadEvents(reply_tx)).is_err() {
            return Vec::new();
        }
        reply_rx.recv().unwrap_or_default()
    }

    pub fn upsert_event(&self, ev: &CalendarEvent) -> Result<(), String> {
        self.send_write(DbWrite::UpsertEvent(ev.clone()))
    }

    pub fn delete_event(&self, id: &str) -> Result<(), String> {
        self.send_write(DbWrite::DeleteEvent(id.to_string()))
    }

    pub fn apply_event_batch(
        &self,
        upserts: &[CalendarEvent],
        delete_ids: &[String],
    ) -> Result<(), String> {
        if upserts.is_empty() && delete_ids.is_empty() {
            return Ok(());
        }
        self.send_write(DbWrite::ApplyEventBatch {
            upserts: upserts.to_vec(),
            delete_ids: delete_ids.to_vec(),
        })
    }

    pub fn load_todos(&self) -> Vec<TodoItem> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self.send_cmd(DbCmd::LoadTodos(reply_tx)).is_err() {
            return Vec::new();
        }
        reply_rx.recv().unwrap_or_default()
    }

    pub fn upsert_todo(&self, todo: &TodoItem) -> Result<(), String> {
        self.send_write(DbWrite::UpsertTodo(todo.clone()))
    }

    pub fn delete_todo(&self, id: &str) -> Result<(), String> {
        self.send_write(DbWrite::DeleteTodo(id.to_string()))
    }

    fn load_kv_json<T: serde::de::DeserializeOwned + Default>(&self, key: &'static str) -> T {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self
            .send_cmd(DbCmd::LoadKv {
                key,
                reply: reply_tx,
            })
            .is_err()
        {
            return T::default();
        }
        let raw = reply_rx.recv().ok().flatten();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_kv_json<T: serde::Serialize>(&self, key: &'static str, value: &T) {
        if let Ok(json) = serde_json::to_string(value) {
            let _ = self.send_write(DbWrite::SaveKv { key, json });
        }
    }

    pub fn load_prefs(&self) -> AppPrefs {
        self.load_kv_json("prefs")
    }

    pub fn save_prefs(&self, prefs: &AppPrefs) {
        self.save_kv_json("prefs", prefs);
    }

    pub fn load_google_config(&self) -> GoogleCalendarConfig {
        self.load_kv_json("google_cal_cfg")
    }

    pub fn save_google_config(&self, cfg: &GoogleCalendarConfig) {
        self.save_kv_json("google_cal_cfg", cfg);
    }

    pub fn load_icloud_config(&self) -> ICloudCalendarConfig {
        self.load_kv_json("icloud_cal_cfg")
    }

    pub fn save_icloud_config(&self, cfg: &ICloudCalendarConfig) {
        self.save_kv_json("icloud_cal_cfg", cfg);
    }

    pub fn load_backup_config(&self) -> BackupConfig {
        self.load_kv_json("backup_cfg")
    }

    pub fn save_backup_config(&self, cfg: &BackupConfig) {
        self.save_kv_json("backup_cfg", cfg);
    }

    /// 以单事务原子恢复 `.day0backup` 快照（支持 `Merge` 合并与 `Replace` 整库回滚），
    /// 绝不触碰本机的 Google/iCloud/Backup 服务器凭据配置。
    pub fn apply_backup_restore(
        &mut self,
        env: &BackupEnvelope,
        mode: RestoreMode,
    ) -> Result<(usize, usize), String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send_cmd(DbCmd::ApplyBackupRestore {
            env: Box::new(env.clone()),
            mode,
            reply: reply_tx,
        })?;
        reply_rx
            .recv()
            .map_err(|_| "数据库写入线程响应中断".to_string())?
    }

    /// 使用 SQLite `VACUUM INTO` 将当前 WAL 数据库一致地导出为独立单文件快照（原子写入目标路径）。
    pub fn export_sqlite_snapshot(&self, target_db: &Path) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.send_cmd(DbCmd::ExportSnapshot {
            target_db: target_db.to_path_buf(),
            reply: reply_tx,
        })?;
        reply_rx
            .recv()
            .map_err(|_| "数据库写入线程响应中断".to_string())?
    }
}

fn push_coalesced_write(batch: &mut Vec<DbWrite>, write: DbWrite) {
    if let DbWrite::SaveKv { key, json } = write {
        if let Some(DbWrite::SaveKv { json: existing, .. }) = batch
            .iter_mut()
            .rev()
            .find(|w| matches!(w, DbWrite::SaveKv { key: k, .. } if *k == key))
        {
            *existing = json;
            return;
        }
        batch.push(DbWrite::SaveKv { key, json });
    } else {
        batch.push(write);
    }
}

fn db_worker_loop(mut conn: Connection, rx: mpsc::Receiver<DbCmd>) {
    let mut write_batch: Vec<DbWrite> = Vec::with_capacity(MAX_WRITE_BATCH);
    while let Ok(first) = rx.recv() {
        match first {
            DbCmd::Write(first_write) => {
                write_batch.clear();
                push_coalesced_write(&mut write_batch, first_write);
                let mut deferred: Option<DbCmd> = None;
                for _ in 1..MAX_WRITE_BATCH {
                    match rx.try_recv() {
                        Ok(DbCmd::Write(w)) => push_coalesced_write(&mut write_batch, w),
                        Ok(other) => {
                            deferred = Some(other);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                exec_write_batch(&mut conn, &mut write_batch);
                if let Some(cmd) = deferred {
                    exec_non_write_cmd(&mut conn, cmd);
                }
            }
            other => exec_non_write_cmd(&mut conn, other),
        }
    }
}

fn exec_write_batch(conn: &mut Connection, batch: &mut Vec<DbWrite>) {
    if batch.is_empty() {
        return;
    }
    let Ok(tx) = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate) else {
        batch.clear();
        return;
    };
    for write in batch.drain(..) {
        let res = match write {
            DbWrite::UpsertEvent(ev) => exec_upsert_event(&tx, &ev),
            DbWrite::DeleteEvent(id) => exec_delete_event(&tx, &id),
            DbWrite::ApplyEventBatch {
                upserts,
                delete_ids,
            } => exec_event_batch_ops(&tx, &upserts, &delete_ids),
            DbWrite::UpsertTodo(todo) => exec_upsert_todo(&tx, &todo),
            DbWrite::DeleteTodo(id) => exec_delete_todo(&tx, &id),
            DbWrite::SaveKv { key, json } => exec_save_kv(&tx, key, &json),
        };
        if res.is_err() {
            return;
        }
    }
    let _ = tx.commit();
}

fn exec_non_write_cmd(conn: &mut Connection, cmd: DbCmd) {
    match cmd {
        DbCmd::Write(_) => {}
        DbCmd::ShrinkMemory => {
            let _ = conn.execute_batch("PRAGMA shrink_memory;");
        }
        DbCmd::LoadEvents(reply) => {
            let _ = reply.send(exec_load_events(conn));
        }
        DbCmd::LoadTodos(reply) => {
            let _ = reply.send(exec_load_todos(conn));
        }
        DbCmd::LoadKv { key, reply } => {
            let _ = reply.send(exec_load_kv_raw(conn, key));
        }
        DbCmd::ApplyBackupRestore { env, mode, reply } => {
            let _ = reply.send(exec_apply_backup_restore(conn, &env, mode));
        }
        DbCmd::ExportSnapshot { target_db, reply } => {
            let _ = reply.send(exec_export_sqlite_snapshot(conn, &target_db));
        }
        DbCmd::Flush(reply) => {
            let _ = reply.send(());
        }
    }
}

fn seed_if_first_run(conn: &mut Connection) -> Result<(), String> {
    let tx = conn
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
    {
        let mut stmt = tx
            .prepare_cached(UPSERT_EVENT_SQL)
            .map_err(|e| format!("预编译初始化示例日程失败：{e}"))?;
        for ev in &samples {
            stmt.execute(params![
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
            ])
            .map_err(|e| format!("初始化示例日程失败：{e}"))?;
        }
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
    {
        let mut stmt = tx
            .prepare_cached(UPSERT_TODO_SQL)
            .map_err(|e| format!("预编译初始化示例待办失败：{e}"))?;
        for t in &todos {
            stmt.execute(params![
                t.id,
                t.title,
                t.notes,
                t.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                t.priority,
                t.color.as_str(),
                i64::from(t.completed),
                t.scheduled_event_id,
                t.created_at_ms,
            ])
            .map_err(|e| format!("初始化示例待办失败：{e}"))?;
        }
    }

    tx.execute(
        "INSERT OR REPLACE INTO kv (k, v) VALUES ('seeded_v1', '1')",
        [],
    )
    .map_err(|e| format!("写入初始化标记失败：{e}"))?;
    tx.commit().map_err(|e| format!("提交初始化事务失败：{e}"))?;
    Ok(())
}

fn exec_load_events(conn: &Connection) -> Vec<CalendarEvent> {
    let mut stmt = match conn.prepare_cached(
        "SELECT id, title, notes, start_date, end_date, all_day, start_min, end_min, color, recurrence, todo_id, completed, secondary, icon, solid_accent, prep_mins, prep_kind, striped, external_source, external_id
         FROM events ORDER BY start_date ASC, start_min ASC",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let fallback = Local::now().date_naive();
    let rows = match stmt.query_map([], |r| {
        let sd: String = r.get(3)?;
        let ed: String = r.get(4)?;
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

fn exec_upsert_event(conn: &Connection, ev: &CalendarEvent) -> Result<(), String> {
    let mut stmt = conn
        .prepare_cached(UPSERT_EVENT_SQL)
        .map_err(|e| format!("保存日程失败：{e}"))?;
    stmt.execute(params![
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
    ])
    .map_err(|e| format!("保存日程失败：{e}"))?;
    Ok(())
}

fn exec_delete_event(conn: &Connection, id: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare_cached("DELETE FROM events WHERE id = ?1")
        .map_err(|e| format!("删除日程失败：{e}"))?;
    stmt.execute(params![id])
        .map_err(|e| format!("删除日程失败：{e}"))?;
    Ok(())
}

fn exec_event_batch_ops(
    conn: &Connection,
    upserts: &[CalendarEvent],
    delete_ids: &[String],
) -> Result<(), String> {
    if !upserts.is_empty() {
        let mut stmt = conn
            .prepare_cached(UPSERT_EVENT_SQL)
            .map_err(|e| format!("预编译批量保存日程失败：{e}"))?;
        for ev in upserts {
            stmt.execute(params![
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
            ])
            .map_err(|e| format!("批量保存日程失败：{e}"))?;
        }
    }
    if !delete_ids.is_empty() {
        let mut stmt = conn
            .prepare_cached("DELETE FROM events WHERE id = ?1")
            .map_err(|e| format!("预编译批量删除日程失败：{e}"))?;
        for id in delete_ids {
            stmt.execute(params![id])
                .map_err(|e| format!("批量删除日程失败：{e}"))?;
        }
    }
    Ok(())
}

fn exec_load_todos(conn: &Connection) -> Vec<TodoItem> {
    let mut stmt = match conn.prepare_cached(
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

fn exec_upsert_todo(conn: &Connection, todo: &TodoItem) -> Result<(), String> {
    let mut stmt = conn
        .prepare_cached(UPSERT_TODO_SQL)
        .map_err(|e| format!("保存待办失败：{e}"))?;
    stmt.execute(params![
        todo.id,
        todo.title,
        todo.notes,
        todo.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
        todo.priority,
        todo.color.as_str(),
        i64::from(todo.completed),
        todo.scheduled_event_id,
        todo.created_at_ms,
    ])
    .map_err(|e| format!("保存待办失败：{e}"))?;
    Ok(())
}

fn exec_delete_todo(conn: &Connection, id: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare_cached("DELETE FROM todos WHERE id = ?1")
        .map_err(|e| format!("删除待办失败：{e}"))?;
    stmt.execute(params![id])
        .map_err(|e| format!("删除待办失败：{e}"))?;
    Ok(())
}

fn exec_load_kv_raw(conn: &Connection, key: &str) -> Option<String> {
    conn.prepare_cached("SELECT v FROM kv WHERE k = ?1")
        .ok()
        .and_then(|mut stmt| stmt.query_row(params![key], |r| r.get(0)).ok())
}

fn exec_save_kv(conn: &Connection, key: &str, json: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare_cached("INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)")
        .map_err(|e| format!("保存配置失败：{e}"))?;
    stmt.execute(params![key, json])
        .map_err(|e| format!("保存配置失败：{e}"))?;
    Ok(())
}

fn exec_apply_backup_restore(
    conn: &mut Connection,
    env: &BackupEnvelope,
    mode: RestoreMode,
) -> Result<(usize, usize), String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| format!("开启恢复事务失败：{e}"))?;

    if mode == RestoreMode::Replace {
        tx.execute("DELETE FROM events", [])
            .map_err(|e| format!("清空旧日程失败：{e}"))?;
        tx.execute("DELETE FROM todos", [])
            .map_err(|e| format!("清空旧待办失败：{e}"))?;
    }

    let mut ev_count = 0usize;
    {
        let mut stmt = tx
            .prepare_cached(UPSERT_EVENT_SQL)
            .map_err(|e| format!("预编译恢复日程失败：{e}"))?;
        for ev in &env.data.events {
            stmt.execute(params![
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
            ])
            .map_err(|e| format!("恢复日程失败：{e}"))?;
            ev_count += 1;
        }
    }

    let mut td_count = 0usize;
    {
        let mut stmt = tx
            .prepare_cached(UPSERT_TODO_SQL)
            .map_err(|e| format!("预编译恢复待办失败：{e}"))?;
        for todo in &env.data.todos {
            stmt.execute(params![
                todo.id,
                todo.title,
                todo.notes,
                todo.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                todo.priority,
                todo.color.as_str(),
                i64::from(todo.completed),
                todo.scheduled_event_id,
                todo.created_at_ms,
            ])
            .map_err(|e| format!("恢复待办失败：{e}"))?;
            td_count += 1;
        }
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

fn exec_export_sqlite_snapshot(conn: &Connection, target_db: &Path) -> Result<(), String> {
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
    conn.execute("VACUUM INTO ?1", params![tmp_str])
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

    #[test]
    fn schema_version_indexes_batch_and_shrink_memory() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "day0_test_batch_{}_{}",
            std::process::id(),
            nanos
        ));
        let db = dir.join("day0.db");
        let store = Day0Store::open_at(&db).expect("open store");

        // 1. user_version == SCHEMA_VERSION & all 4 secondary indexes created
        {
            let inspect = Connection::open(&db).expect("open inspect conn");
            let ver: i32 = inspect
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(ver, SCHEMA_VERSION);
            for idx in [
                "idx_events_dates",
                "idx_events_external",
                "idx_events_todo",
                "idx_todos_order",
            ] {
                let exists: i64 = inspect
                    .query_row(
                        "SELECT COUNT(1) FROM sqlite_master WHERE type='index' AND name=?1",
                        params![idx],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(exists, 1, "missing index {idx}");
            }
        }

        // 2. apply_event_batch atomically upserts & deletes in a single transaction
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let mk = |id: &str, title: &str| CalendarEvent {
            id: id.into(),
            title: title.into(),
            notes: String::new(),
            start_date: d,
            end_date: d,
            all_day: false,
            start_min: 9 * 60,
            end_min: 10 * 60,
            color: CalendarColor::Mint,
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
        };
        store
            .apply_event_batch(&[mk("b-1", "A"), mk("b-2", "B")], &[])
            .expect("batch insert");
        let loaded = store.load_events();
        assert!(loaded.iter().any(|e| e.id == "b-1" && e.title == "A"));
        assert!(loaded.iter().any(|e| e.id == "b-2" && e.title == "B"));

        store
            .apply_event_batch(&[mk("b-1", "A-updated")], &["b-2".to_string()])
            .expect("batch update+delete");
        let loaded2 = store.load_events();
        assert!(loaded2.iter().any(|e| e.id == "b-1" && e.title == "A-updated"));
        assert!(!loaded2.iter().any(|e| e.id == "b-2"));

        // 3. shrink_memory succeeds silently
        store.shrink_memory();
        drop(store);

        // 4. Reopen hits fast path (user_version == 8) without errors
        let reopened = Day0Store::open_at(&db).expect("reopen");
        assert!(reopened.load_events().iter().any(|e| e.id == "b-1"));
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn async_writer_preserves_fifo_coalesces_kv_and_flushes_on_drop() {
        fn assert_send<T: Send>() {}
        assert_send::<Day0Store>();

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "day0_test_async_fifo_{}_{}",
            std::process::id(),
            nanos
        ));
        let db = dir.join("day0.db");
        let store = Day0Store::open_at(&db).expect("open store");
        let d = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();

        // Burst of consecutive prefs writes (coalesced) + event upsert/delete/upsert
        let mut prefs = store.load_prefs();
        for i in 0..20 {
            prefs.weather_city_name = format!("City-{i}");
            store.save_prefs(&prefs);
        }
        let mk = |id: &str, title: &str| CalendarEvent {
            id: id.into(),
            title: title.into(),
            notes: String::new(),
            start_date: d,
            end_date: d,
            all_day: false,
            start_min: 10 * 60,
            end_min: 11 * 60,
            color: CalendarColor::Sky,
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
        };
        store.upsert_event(&mk("fifo-1", "v1")).expect("u1");
        store.delete_event("fifo-1").expect("d1");
        store.upsert_event(&mk("fifo-1", "v2")).expect("u2");
        store.upsert_event(&mk("fifo-2", "temp")).expect("u3");
        store.delete_event("fifo-2").expect("d2");

        // Immediate FIFO reads see exact latest state
        assert_eq!(store.load_prefs().weather_city_name, "City-19");
        let evs = store.load_events();
        assert_eq!(
            evs.iter().find(|e| e.id == "fifo-1").map(|e| e.title.as_str()),
            Some("v2")
        );
        assert!(!evs.iter().any(|e| e.id == "fifo-2"));

        // Queue final write and drop without explicit flush — Drop must commit durably
        prefs.weather_city_name = "FinalOnDrop".to_string();
        store.save_prefs(&prefs);
        store.upsert_event(&mk("fifo-3", "persisted-on-drop")).expect("u4");
        drop(store);

        let reopened = Day0Store::open_at(&db).expect("reopen");
        reopened.flush();
        assert_eq!(reopened.load_prefs().weather_city_name, "FinalOnDrop");
        assert!(reopened
            .load_events()
            .iter()
            .any(|e| e.id == "fifo-3" && e.title == "persisted-on-drop"));
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
