use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use day0_core::backup::{
    BackupEnvelope, SnapshotSlot, parse_and_verify_backup, select_gfs_prune_ids, sha256_hex,
};
use day0_core::google_cal::export_events_to_ics;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const INDEX_FILE: &str = "index.json";
const REVISIONS_DIR: &str = "revisions";
const SECRETS_FILE: &str = "server.secrets.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RevisionMeta {
    pub rev: u64,
    pub filename: String,
    pub exported_at: String,
    pub received_at: String,
    pub device_name: String,
    pub checksum: String,
    pub events_count: usize,
    pub todos_count: usize,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_time_checksum: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoreIndex {
    next_rev: u64,
    head_rev: Option<u64>,
    revisions: Vec<RevisionMeta>,
}

impl Default for StoreIndex {
    fn default() -> Self {
        Self {
            next_rev: 1,
            head_rev: None,
            revisions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveResult {
    pub rev: u64,
    pub checksum: String,
    pub events_count: usize,
    pub todos_count: usize,
    pub exported_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_time_checksum: Option<String>,
}

#[derive(Debug)]
pub enum StoreError {
    InvalidPayload(String),
    HeadConflict { head_rev: Option<u64> },
    Internal(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedSecrets {
    #[serde(default)]
    token: String,
    #[serde(default)]
    ics_token: String,
}

#[derive(Clone, Debug)]
pub struct ResolvedSecrets {
    pub token: String,
    pub token_generated: bool,
    pub ics_token: String,
    pub ics_token_generated: bool,
    pub secrets_path: PathBuf,
}

/// 生成 32 字节（64 位十六进制）随机令牌（基于 UUID v4 + SHA-256）。
pub fn generate_secret_token() -> String {
    let mut seed = Vec::with_capacity(80);
    for _ in 0..4 {
        seed.extend_from_slice(Uuid::new_v4().as_bytes());
    }
    seed.extend_from_slice(&Utc::now().timestamp_nanos_opt().unwrap_or(0).to_le_bytes());
    sha256_hex(&seed)
}

/// 解析访问令牌与 `.ics` 订阅令牌：优先使用传入的 CLI/环境变量值，
/// 否则从 `<data_dir>/server.secrets.json` 加载，缺失时生成新令牌并持久化。
pub fn resolve_secrets(
    data_dir: &Path,
    token_override: Option<String>,
    ics_token_override: Option<String>,
) -> Result<ResolvedSecrets, String> {
    fs::create_dir_all(data_dir)
        .map_err(|e| format!("failed to create data dir {}: {e}", data_dir.display()))?;
    let secrets_path = data_dir.join(SECRETS_FILE);

    let mut persisted = if secrets_path.exists() {
        let raw = fs::read_to_string(&secrets_path)
            .map_err(|e| format!("failed to read {}: {e}", secrets_path.display()))?;
        serde_json::from_str::<PersistedSecrets>(&raw)
            .map_err(|e| format!("invalid {}: {e}", secrets_path.display()))?
    } else {
        PersistedSecrets::default()
    };

    let mut dirty = false;
    let mut token_generated = false;
    let token = match token_override.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(t) => t,
        None if !persisted.token.trim().is_empty() => persisted.token.trim().to_string(),
        None => {
            let t = generate_secret_token();
            persisted.token = t.clone();
            token_generated = true;
            dirty = true;
            t
        }
    };

    let mut ics_token_generated = false;
    let ics_token = match ics_token_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(t) => t,
        None if !persisted.ics_token.trim().is_empty() => persisted.ics_token.trim().to_string(),
        None => {
            let t = generate_secret_token();
            persisted.ics_token = t.clone();
            ics_token_generated = true;
            dirty = true;
            t
        }
    };

    if dirty {
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|e| format!("failed to serialize secrets: {e}"))?;
        atomic_write(&secrets_path, json.as_bytes(), true)
            .map_err(|e| format!("failed to write {}: {e}", secrets_path.display()))?;
    }

    Ok(ResolvedSecrets {
        token,
        token_generated,
        ics_token,
        ics_token_generated,
        secrets_path,
    })
}

pub struct BackupStore {
    revisions_dir: PathBuf,
    index_path: PathBuf,
    index: StoreIndex,
}

impl BackupStore {
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        let revisions_dir = data_dir.join(REVISIONS_DIR);
        fs::create_dir_all(&revisions_dir).map_err(|e| {
            format!(
                "failed to create revisions dir {}: {e}",
                revisions_dir.display()
            )
        })?;

        let index_path = data_dir.join(INDEX_FILE);
        let index = if index_path.exists() {
            let raw = fs::read_to_string(&index_path)
                .map_err(|e| format!("failed to read {}: {e}", index_path.display()))?;
            let mut idx: StoreIndex = serde_json::from_str(&raw)
                .map_err(|e| format!("invalid {}: {e}", index_path.display()))?;
            if idx.next_rev == 0 {
                idx.next_rev = 1;
            }
            idx
        } else {
            StoreIndex::default()
        };

        Ok(Self {
            revisions_dir,
            index_path,
            index,
        })
    }

    pub fn head_rev(&self) -> Option<u64> {
        self.index.head_rev
    }

    pub fn revision_count(&self) -> usize {
        self.index.revisions.len()
    }

    #[allow(dead_code)]
    pub fn save_backup(&mut self, raw_json: &str) -> Result<SaveResult, StoreError> {
        self.save_backup_checked(raw_json, None)
    }

    #[allow(dead_code)]
    pub fn save_backup_checked(
        &mut self,
        raw_json: &str,
        expected_head_rev: Option<u64>,
    ) -> Result<SaveResult, StoreError> {
        let env = parse_and_verify_backup(raw_json).map_err(StoreError::InvalidPayload)?;
        self.save_backup_verified(raw_json, env, expected_head_rev)
    }

    pub fn save_backup_verified(
        &mut self,
        raw_json: &str,
        env: BackupEnvelope,
        expected_head_rev: Option<u64>,
    ) -> Result<SaveResult, StoreError> {
        if let Some(expected) = expected_head_rev
            && self.index.head_rev.unwrap_or(0) != expected
        {
            return Err(StoreError::HeadConflict {
                head_rev: self.index.head_rev,
            });
        }

        let same_screen_time = |existing_cs: &Option<String>, incoming_cs: &Option<String>| {
            match (existing_cs, incoming_cs) {
                (None, None) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            }
        };

        // 内容哈希去重：仅当日历主数据与屏幕时间 SHA-256 均一致且文件仍在磁盘时才复用 head，
        // 避免仅更新屏幕时间但日历未变化时被错误去重丢弃。
        if let Some(head) = self.index.head_rev
            && let Some(existing) = self.index.revisions.iter().find(|r| r.rev == head)
            && existing.checksum.eq_ignore_ascii_case(&env.checksum)
            && same_screen_time(&existing.screen_time_checksum, &env.screen_time_checksum)
            && is_safe_filename(&existing.filename)
            && self.revisions_dir.join(&existing.filename).is_file()
        {
            return Ok(SaveResult {
                rev: existing.rev,
                checksum: existing.checksum.clone(),
                events_count: existing.events_count,
                todos_count: existing.todos_count,
                exported_at: existing.exported_at.clone(),
                screen_time_checksum: existing.screen_time_checksum.clone(),
            });
        }

        let rev = self.index.next_rev;
        let filename = format!("rev-{rev:06}.day0backup");
        let file_path = self.revisions_dir.join(&filename);
        atomic_write(&file_path, raw_json.as_bytes(), false)
            .map_err(|e| StoreError::Internal(format!("failed to write revision file: {e}")))?;

        let now_utc = Utc::now();
        let meta = RevisionMeta {
            rev,
            filename,
            exported_at: env.exported_at.clone(),
            received_at: now_utc.to_rfc3339(),
            device_name: env.device_name.clone(),
            checksum: env.checksum.clone(),
            events_count: env.stats.events_count,
            todos_count: env.stats.todos_count,
            size_bytes: raw_json.len() as u64,
            screen_time_checksum: env.screen_time_checksum.clone(),
        };

        let mut next_index = self.index.clone();
        next_index.next_rev = rev.saturating_add(1);
        next_index.head_rev = Some(rev);
        next_index.revisions.push(meta);

        // Run GFS rotation on next_index while never pruning head_rev;
        // defer removing revision files until index.json is durably persisted.
        let slots: Vec<SnapshotSlot> = next_index
            .revisions
            .iter()
            .map(|r| SnapshotSlot {
                id: r.rev.to_string(),
                created_at_utc: DateTime::parse_from_rfc3339(&r.received_at)
                    .map(|dt| dt.with_timezone(&Utc))
                    .unwrap_or(now_utc),
                is_safety: false,
            })
            .collect();
        let head = next_index.head_rev;
        let prune_ids: std::collections::HashSet<u64> = select_gfs_prune_ids(&slots, now_utc)
            .into_iter()
            .filter_map(|id| id.parse::<u64>().ok())
            .filter(|id| Some(*id) != head)
            .collect();

        let mut to_remove = Vec::new();
        if !prune_ids.is_empty() {
            let mut kept = Vec::with_capacity(next_index.revisions.len());
            for item in next_index.revisions.drain(..) {
                if prune_ids.contains(&item.rev) {
                    to_remove.push(item.filename);
                } else {
                    kept.push(item);
                }
            }
            next_index.revisions = kept;
        }

        if let Err(err) = self.persist_index_data(&next_index) {
            let _ = fs::remove_file(&file_path);
            return Err(err);
        }

        self.index = next_index;
        for fname in to_remove {
            if is_safe_filename(&fname) {
                let _ = fs::remove_file(self.revisions_dir.join(fname));
            }
        }

        Ok(SaveResult {
            rev,
            checksum: env.checksum,
            events_count: env.stats.events_count,
            todos_count: env.stats.todos_count,
            exported_at: env.exported_at,
            screen_time_checksum: env.screen_time_checksum,
        })
    }

    pub fn list_revisions(&self) -> (Option<u64>, Vec<RevisionMeta>) {
        let mut list = self.index.revisions.clone();
        list.sort_by_key(|a| std::cmp::Reverse(a.rev));
        (self.index.head_rev, list)
    }

    pub fn get_revision_raw(&self, rev: u64) -> Result<Option<String>, StoreError> {
        let Some(meta) = self.index.revisions.iter().find(|r| r.rev == rev) else {
            return Ok(None);
        };
        if !is_safe_filename(&meta.filename) {
            return Err(StoreError::Internal("invalid revision filename".to_string()));
        }
        let path = self.revisions_dir.join(&meta.filename);
        match fs::read_to_string(&path) {
            Ok(raw) => Ok(Some(raw)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StoreError::Internal(format!("failed to read revision: {e}"))),
        }
    }

    pub fn get_latest_raw(&self) -> Result<Option<String>, StoreError> {
        let Some(head) = self.index.head_rev else {
            return Ok(None);
        };
        self.get_revision_raw(head)
    }

    pub fn promote_revision(&mut self, rev: u64) -> Result<Option<u64>, StoreError> {
        let Some(meta) = self.index.revisions.iter().find(|r| r.rev == rev) else {
            return Ok(None);
        };
        if !is_safe_filename(&meta.filename) {
            return Err(StoreError::Internal("invalid revision filename".to_string()));
        }
        let path = self.revisions_dir.join(&meta.filename);
        if !path.is_file() {
            return Ok(None);
        }
        let mut next_index = self.index.clone();
        next_index.head_rev = Some(rev);
        self.persist_index_data(&next_index)?;
        self.index = next_index;
        Ok(Some(rev))
    }

    pub fn export_head_ics(&self) -> Result<String, StoreError> {
        let Some(raw) = self.get_latest_raw()? else {
            return Ok(export_events_to_ics(&[]));
        };
        let env = parse_and_verify_backup(&raw)
            .map_err(|e| StoreError::Internal(format!("stored head backup invalid: {e}")))?;
        Ok(export_events_to_ics(&env.data.events))
    }

    fn persist_index_data(&self, index: &StoreIndex) -> Result<(), StoreError> {
        let json = serde_json::to_string_pretty(index)
            .map_err(|e| StoreError::Internal(format!("failed to serialize index: {e}")))?;
        atomic_write(&self.index_path, json.as_bytes(), false)
            .map_err(|e| StoreError::Internal(format!("failed to persist index: {e}")))
    }
}

fn is_safe_filename(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.contains("..")
}

fn atomic_write(target: &Path, bytes: &[u8], restrictive: bool) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let tmp_name = format!(
        ".{}.tmp-{}-{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        std::process::id(),
        Uuid::new_v4().simple()
    );
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        #[cfg(unix)]
        if restrictive {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        }
        #[cfg(not(unix))]
        let _ = restrictive;

        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        let mut last_err = None;
        for attempt in 0..3 {
            match fs::rename(&tmp_path, target) {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 2 {
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                }
            }
        }
        if let Some(e) = last_err {
            return Err(e);
        }
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use day0_core::backup::{build_backup_envelope, serialize_backup_envelope};
    use day0_core::model::{AppPrefs, CalendarColor, CalendarEvent, PrepKind, Recurrence};

    fn make_raw_backup(title: &str) -> String {
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let ev = CalendarEvent {
            id: format!("ev-{title}"),
            title: title.to_string(),
            notes: String::new(),
            start_date: d,
            end_date: d,
            all_day: false,
            start_min: 9 * 60,
            end_min: 10 * 60,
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
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let env = build_backup_envelope(&[ev], &[], &AppPrefs::default(), "TestPC").unwrap();
        serialize_backup_envelope(&env).unwrap()
    }

    #[test]
    fn failed_index_persist_leaves_in_memory_state_and_revision_files_intact() {
        let dir = std::env::temp_dir().join(format!("day0-store-atomic-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let mut store = BackupStore::open(dir.clone()).unwrap();
        let r1 = store.save_backup(&make_raw_backup("One")).unwrap();
        let r2 = store.save_backup(&make_raw_backup("Two")).unwrap();
        assert_eq!(r1.rev, 1);
        assert_eq!(r2.rev, 2);
        assert_eq!(store.head_rev(), Some(2));
        assert_eq!(store.revision_count(), 2);

        // Replace index.json with a directory so atomic_write rename into index.json fails
        let index_path = dir.join(INDEX_FILE);
        fs::remove_file(&index_path).unwrap();
        fs::create_dir(&index_path).unwrap();

        // promote_revision failure must NOT mutate head_rev in memory
        assert!(store.promote_revision(1).is_err());
        assert_eq!(store.head_rev(), Some(2));

        // save_backup failure must NOT mutate head_rev/revision_count, leave orphan rev file, or delete existing revisions
        assert!(store.save_backup(&make_raw_backup("Three")).is_err());
        assert_eq!(store.head_rev(), Some(2));
        assert_eq!(store.revision_count(), 2);
        assert!(dir.join(REVISIONS_DIR).join("rev-000001.day0backup").is_file());
        assert!(dir.join(REVISIONS_DIR).join("rev-000002.day0backup").is_file());
        assert!(!dir.join(REVISIONS_DIR).join("rev-000003.day0backup").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
