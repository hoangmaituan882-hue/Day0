use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration, Local, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{AppPrefs, CalendarEvent, TodoItem};

pub const BACKUP_SCHEMA_VERSION: u32 = 1;

/// 自动备份频率。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupInterval {
    #[default]
    Hourly,
    Daily,
}

impl BackupInterval {
    pub const ALL: [Self; 2] = [Self::Hourly, Self::Daily];

    pub fn index(self) -> usize {
        match self {
            Self::Hourly => 0,
            Self::Daily => 1,
        }
    }

    pub fn secs(self) -> i64 {
        match self {
            Self::Hourly => 60 * 60,
            Self::Daily => 24 * 60 * 60,
        }
    }
}

/// 恢复备份策略：合并保留本机新建，或整库原子回滚（调用方应先打 `pre-restore` 安全快照）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreMode {
    Merge,
    Replace,
}

/// 备份与自托管服务器配置（保存于 SQLite `kv` 表 `backup_cfg` 键，不包含在导出备份中）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupConfig {
    #[serde(default = "default_true")]
    pub auto_enabled: bool,
    #[serde(default)]
    pub interval: BackupInterval,
    /// 自定义本地自动备份目录（空字符串表示默认 `<数据目录>/backups`）
    #[serde(default)]
    pub local_dir: String,
    #[serde(default)]
    pub server_enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub server_token: String,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub last_local_backup_ts: i64,
    #[serde(default)]
    pub last_remote_backup_ts: i64,
    #[serde(default)]
    pub last_remote_rev: u64,
}

fn default_true() -> bool {
    true
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Day0-Desktop".to_string())
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            auto_enabled: true,
            interval: BackupInterval::Hourly,
            local_dir: String::new(),
            server_enabled: false,
            server_url: String::new(),
            server_token: String::new(),
            device_name: default_device_name(),
            last_local_backup_ts: 0,
            last_remote_backup_ts: 0,
            last_remote_rev: 0,
        }
    }
}

impl BackupConfig {
    pub fn has_valid_server(&self) -> bool {
        let u = self.server_url.trim();
        self.server_enabled
            && (u.starts_with("https://") || u.starts_with("http://"))
            && !self.server_token.trim().is_empty()
    }

    pub fn normalized_server_url(&self) -> String {
        self.server_url.trim().trim_end_matches('/').to_string()
    }
}

/// `.day0backup` 内部脱敏数据载荷（绝不含 Google OAuth / Apple iCloud / Backup Server 密钥）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupPayload {
    pub events: Vec<CalendarEvent>,
    pub todos: Vec<TodoItem>,
    pub prefs: AppPrefs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupStats {
    pub events_count: usize,
    pub todos_count: usize,
}

/// 标准 `.day0backup` 快照清单文件（UTF-8 JSON + SHA-256 完整性校验）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupEnvelope {
    pub schema_version: u32,
    pub exported_at: String,
    pub device_name: String,
    pub checksum: String,
    pub stats: BackupStats,
    pub data: BackupPayload,
}

/// 构建脱敏的 `.day0backup` 快照并计算 SHA-256 校验和。
pub fn build_backup_envelope(
    events: &[CalendarEvent],
    todos: &[TodoItem],
    prefs: &AppPrefs,
    device_name: &str,
) -> Result<BackupEnvelope, String> {
    let mut sanitized_prefs = prefs.clone();
    // 本机路径与运行时目录不跨机污染
    sanitized_prefs.clipflow_data_dir = None;

    let payload = BackupPayload {
        events: events.to_vec(),
        todos: todos.to_vec(),
        prefs: sanitized_prefs,
    };
    let canonical = serde_json::to_string(&payload)
        .map_err(|e| format!("序列化备份数据失败：{e}"))?;
    let checksum = sha256_hex(canonical.as_bytes());
    let dev = if device_name.trim().is_empty() {
        default_device_name()
    } else {
        device_name.trim().to_string()
    };

    Ok(BackupEnvelope {
        schema_version: BACKUP_SCHEMA_VERSION,
        exported_at: Local::now().to_rfc3339(),
        device_name: dev,
        checksum,
        stats: BackupStats {
            events_count: payload.events.len(),
            todos_count: payload.todos.len(),
        },
        data: payload,
    })
}

/// 将快照编码为格式化的 `.day0backup` UTF-8 JSON 文本。
pub fn serialize_backup_envelope(env: &BackupEnvelope) -> Result<String, String> {
    serde_json::to_string_pretty(env).map_err(|e| format!("编码备份文件失败：{e}"))
}

/// 解析并校验 `.day0backup` 文本（验证版本与 SHA-256，防止损坏或篡改文件污染数据库）。
pub fn parse_and_verify_backup(raw: &str) -> Result<BackupEnvelope, String> {
    let env: BackupEnvelope =
        serde_json::from_str(raw).map_err(|e| format!("备份文件格式无效：{e}"))?;
    if env.schema_version == 0 || env.schema_version > BACKUP_SCHEMA_VERSION {
        return Err(format!("不支持的备份版本：v{}", env.schema_version));
    }
    let canonical = serde_json::to_string(&env.data)
        .map_err(|e| format!("校验备份数据失败：{e}"))?;
    let actual = sha256_hex(canonical.as_bytes());
    if !actual.eq_ignore_ascii_case(env.checksum.trim()) {
        return Err("备份文件校验失败（SHA-256 不匹配，文件可能已损坏）".to_string());
    }
    Ok(env)
}

/// 计算当前日程与待办内容的稳定 64 位指纹（用于变更驱动自动备份，无变更则零 IO / 零网络）。
pub fn compute_data_fingerprint(events: &[CalendarEvent], todos: &[TodoItem]) -> u64 {
    let ev_json = serde_json::to_string(events).unwrap_or_default();
    let td_json = serde_json::to_string(todos).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in ev_json.bytes().chain(std::iter::once(0xff)).chain(td_json.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 历史快照时间线项（供 GFS 轮转裁剪使用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotSlot {
    pub id: String,
    pub created_at_utc: DateTime<Utc>,
    /// 恢复前安全快照在短期内受保护不优先裁剪
    pub is_safety: bool,
}

/// GFS（祖父-父-子）轮转策略：返回应当**删除**的旧快照 ID 列表。
/// 保留规则（去重并集）：
/// - 最近 24 小时内最多保留最新 8 份；
/// - 最近 7 天内每天保留最新 1 份；
/// - 最近 12 周内每周保留最新 1 份；
/// - 最近的 `pre-restore` 安全快照最多额外保留 3 份。
pub fn select_gfs_prune_ids(slots: &[SnapshotSlot], now_utc: DateTime<Utc>) -> Vec<String> {
    let mut sorted: Vec<&SnapshotSlot> = slots.iter().collect();
    sorted.sort_by(|a, b| b.created_at_utc.cmp(&a.created_at_utc));

    let mut keep: BTreeSet<&str> = BTreeSet::new();
    let mut recent_24h = 0usize;
    let mut kept_days: BTreeSet<(i32, u32)> = BTreeSet::new();
    let mut kept_weeks: BTreeSet<(i32, u32)> = BTreeSet::new();
    let mut kept_safety = 0usize;

    let cut_24h = now_utc - Duration::hours(24);
    let cut_7d = now_utc - Duration::days(7);
    let cut_12w = now_utc - Duration::weeks(12);

    for (idx, s) in sorted.iter().enumerate() {
        // 永远至少保留最新 1 份快照
        if idx == 0 {
            keep.insert(s.id.as_str());
        }
        if s.is_safety && kept_safety < 3 {
            keep.insert(s.id.as_str());
            kept_safety += 1;
        }
        if s.created_at_utc >= cut_24h && recent_24h < 8 {
            keep.insert(s.id.as_str());
            recent_24h += 1;
        }
        if s.created_at_utc >= cut_7d {
            let day_key = (s.created_at_utc.year(), s.created_at_utc.ordinal());
            if kept_days.insert(day_key) {
                keep.insert(s.id.as_str());
            }
        }
        if s.created_at_utc >= cut_12w {
            let iso = s.created_at_utc.iso_week();
            let week_key = (iso.year(), iso.week());
            if kept_weeks.insert(week_key) {
                keep.insert(s.id.as_str());
            }
        }
    }

    sorted
        .into_iter()
        .filter(|s| !keep.contains(s.id.as_str()))
        .map(|s| s.id.clone())
        .collect()
}

/// 纯 Rust 标准 FIPS 180-4 SHA-256（零额外依赖）。
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CalendarColor, PrepKind, Recurrence};
    use chrono::NaiveDate;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn backup_envelope_roundtrip_verifies_checksum_and_sanitizes_prefs() {
        let ev = CalendarEvent {
            id: "ev-1".to_string(),
            title: "项目评审".to_string(),
            notes: "讨论备份方案".to_string(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            all_day: false,
            start_min: 10 * 60,
            end_min: 11 * 60,
            color: CalendarColor::Sky,
            recurrence: Recurrence::None,
            todo_id: None,
            completed: false,
            secondary: false,
            icon: None,
            solid_accent: true,
            prep_mins: 15,
            prep_kind: PrepKind::Drive,
            striped: false,
            external_source: None,
            external_id: None,
        };
        let mut prefs = AppPrefs::default();
        prefs.clipflow_data_dir = Some("C:\\secret\\local".to_string());

        let env = build_backup_envelope(&[ev], &[], &prefs, "WorkPC").unwrap();
        assert_eq!(env.stats.events_count, 1);
        assert!(env.data.prefs.clipflow_data_dir.is_none());

        let json = serialize_backup_envelope(&env).unwrap();
        let parsed = parse_and_verify_backup(&json).unwrap();
        assert_eq!(parsed.data.events.len(), 1);
        assert_eq!(parsed.data.events[0].title, "项目评审");

        let tampered = json.replace("项目评审", "被篡改标题");
        assert!(parse_and_verify_backup(&tampered).is_err());
    }

    #[test]
    fn gfs_rotation_keeps_recent_daily_weekly_and_prunes_excess() {
        let now = Utc::now();
        let mut slots = Vec::new();
        // 12 份在最近 24h 内（应保留最新 8 份，裁掉 4 份）
        for i in 0..12 {
            slots.push(SnapshotSlot {
                id: format!("h-{i}"),
                created_at_utc: now - Duration::minutes(i * 45),
                is_safety: false,
            });
        }
        // 20 周前极老快照（应裁剪）
        slots.push(SnapshotSlot {
            id: "ancient".to_string(),
            created_at_utc: now - Duration::weeks(20),
            is_safety: false,
        });
        // 1 份安全快照（应保留）
        slots.push(SnapshotSlot {
            id: "safety-1".to_string(),
            created_at_utc: now - Duration::weeks(15),
            is_safety: true,
        });

        let pruned = select_gfs_prune_ids(&slots, now);
        assert!(pruned.contains(&"ancient".to_string()));
        assert!(!pruned.contains(&"safety-1".to_string()));
        assert!(!pruned.contains(&"h-0".to_string()));
        assert!(pruned.contains(&"h-11".to_string()));
    }
}
