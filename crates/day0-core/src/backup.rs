use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration, Local, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{AppPrefs, CalendarEvent, TodoItem};
use crate::screen_time_sync::{ScreenTimeSyncSnapshot, validate_sync_snapshot};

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
    #[serde(default)]
    pub last_synced_fingerprint: String,
    #[serde(default)]
    pub last_screen_time_checksum: String,
    #[serde(default)]
    pub last_local_edit_ts: i64,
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
            last_synced_fingerprint: String::new(),
            last_screen_time_checksum: String::new(),
            last_local_edit_ts: 0,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_time: Option<ScreenTimeSyncSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_time_checksum: Option<String>,
}

/// 计算屏幕时间同步快照的规范 SHA-256 校验和。
pub fn compute_screen_time_checksum(st: &ScreenTimeSyncSnapshot) -> Result<String, String> {
    let canonical = serde_json::to_string(st)
        .map_err(|e| format!("序列化屏幕时间快照失败：{e}"))?;
    Ok(sha256_hex(canonical.as_bytes()))
}

/// 构建脱敏的 `.day0backup` 快照并计算 SHA-256 校验和（可选携带屏幕时间快照）。
pub fn build_backup_envelope_with_screen_time(
    events: &[CalendarEvent],
    todos: &[TodoItem],
    prefs: &AppPrefs,
    device_name: &str,
    screen_time: Option<ScreenTimeSyncSnapshot>,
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

    let screen_time_checksum = match screen_time.as_ref() {
        Some(st) => {
            validate_sync_snapshot(st)?;
            Some(compute_screen_time_checksum(st)?)
        }
        None => None,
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
        screen_time,
        screen_time_checksum,
    })
}

/// 构建脱敏的 `.day0backup` 快照并计算 SHA-256 校验和（不携带屏幕时间快照）。
pub fn build_backup_envelope(
    events: &[CalendarEvent],
    todos: &[TodoItem],
    prefs: &AppPrefs,
    device_name: &str,
) -> Result<BackupEnvelope, String> {
    build_backup_envelope_with_screen_time(events, todos, prefs, device_name, None)
}

/// 将快照编码为 `.day0backup` UTF-8 JSON 文本（含屏幕时间时使用紧凑 JSON，否则美化输出）。
pub fn serialize_backup_envelope(env: &BackupEnvelope) -> Result<String, String> {
    if env.screen_time.is_some() {
        serde_json::to_string(env).map_err(|e| format!("编码备份文件失败：{e}"))
    } else {
        serde_json::to_string_pretty(env).map_err(|e| format!("编码备份文件失败：{e}"))
    }
}

fn skip_json_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

fn skip_json_string(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                if i > bytes.len() {
                    return None;
                }
            }
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn skip_json_value(bytes: &[u8], start: usize) -> Option<usize> {
    match *bytes.get(start)? {
        b'"' => skip_json_string(bytes, start),
        b'{' | b'[' => {
            let mut depth = 1usize;
            let mut i = start + 1;
            while i < bytes.len() && depth > 0 {
                match bytes[i] {
                    b'"' => i = skip_json_string(bytes, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            (depth == 0).then_some(i)
        }
        _ => {
            let mut i = start;
            while i < bytes.len()
                && !matches!(bytes[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
            {
                i += 1;
            }
            (i > start).then_some(i)
        }
    }
}

/// 在顶层 JSON 对象中定位指定成员的原始值切片（零额外依赖，严格遵循字符串转义与嵌套层级）。
fn extract_top_level_json_field<'a>(raw: &'a str, target: &str) -> Option<&'a str> {
    let bytes = raw.as_bytes();
    let mut i = skip_json_ws(bytes, 0);
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i = skip_json_ws(bytes, i + 1);
    if bytes.get(i) == Some(&b'}') {
        return None;
    }
    while i < bytes.len() {
        let key_start = i;
        let key_end = skip_json_string(bytes, key_start)?;
        let key_slice = raw.get(key_start..key_end)?;
        let key_matches = if !key_slice.as_bytes().contains(&b'\\') {
            &key_slice[1..key_slice.len() - 1] == target
        } else {
            serde_json::from_str::<String>(key_slice)
                .ok()
                .is_some_and(|decoded| decoded == target)
        };

        i = skip_json_ws(bytes, key_end);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        let val_start = skip_json_ws(bytes, i + 1);
        let val_end = skip_json_value(bytes, val_start)?;
        if key_matches {
            return raw.get(val_start..val_end);
        }

        i = skip_json_ws(bytes, val_end);
        match bytes.get(i) {
            Some(&b',') => i = skip_json_ws(bytes, i + 1),
            Some(&b'}') => break,
            _ => return None,
        }
    }
    None
}

/// 压缩 JSON 原始切片中字符串字面量之外的空白字节，精确复现 `serde_json::to_string` 紧凑字节。
fn compact_json_bytes(raw: &str) -> Vec<u8> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
        } else if b == b'"' {
            in_string = true;
            out.push(b);
            i += 1;
        } else if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// 解析并校验 `.day0backup` 文本（验证版本、主数据与可选屏幕时间 SHA-256 及词典下标完整性）。
pub fn parse_and_verify_backup(raw: &str) -> Result<BackupEnvelope, String> {
    let env: BackupEnvelope =
        serde_json::from_str(raw).map_err(|e| format!("备份文件格式无效：{e}"))?;
    if env.schema_version == 0 || env.schema_version > BACKUP_SCHEMA_VERSION {
        return Err(format!("不支持的备份版本：v{}", env.schema_version));
    }
    let raw_data = extract_top_level_json_field(raw, "data")
        .ok_or_else(|| "备份文件缺少 data 字段".to_string())?;
    let actual = sha256_hex(&compact_json_bytes(raw_data));
    if !actual.eq_ignore_ascii_case(env.checksum.trim()) {
        return Err("备份文件校验失败（SHA-256 不匹配，文件可能已损坏）".to_string());
    }
    match (&env.screen_time, &env.screen_time_checksum) {
        (None, None) => {}
        (Some(_), None) => {
            return Err("备份文件包含屏幕时间数据但缺少校验和".to_string());
        }
        (None, Some(_)) => {
            return Err("备份文件包含屏幕时间校验和但缺少数据".to_string());
        }
        (Some(st), Some(expected_cs)) => {
            validate_sync_snapshot(st)?;
            let raw_st = extract_top_level_json_field(raw, "screen_time")
                .ok_or_else(|| "备份文件缺少 screen_time 字段".to_string())?;
            let actual_st = sha256_hex(&compact_json_bytes(raw_st));
            if !actual_st.eq_ignore_ascii_case(expected_cs.trim()) {
                return Err(
                    "屏幕时间数据校验失败（SHA-256 不匹配，文件可能已损坏）".to_string(),
                );
            }
        }
    }
    Ok(env)
}

/// 统一三向同步状态机决策结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerSyncDecision {
    Push,
    UpToDate,
    Pull,
    Conflict,
}

/// 根据远端修订号、本地上次同步基线指纹与待推增量载荷决定下一步同步动作。
pub fn decide_server_sync(
    remote_head_rev: u64,
    last_remote_rev: u64,
    local_fp: &str,
    last_synced_fp: &str,
    local_empty: bool,
    has_extra_push_payload: bool,
) -> ServerSyncDecision {
    if remote_head_rev == 0 {
        return ServerSyncDecision::Push;
    }
    if remote_head_rev == last_remote_rev {
        if last_synced_fp.trim().is_empty()
            || local_fp != last_synced_fp
            || has_extra_push_payload
        {
            ServerSyncDecision::Push
        } else {
            ServerSyncDecision::UpToDate
        }
    } else {
        let rolled_back = last_remote_rev > 0 && remote_head_rev < last_remote_rev;
        let local_unchanged =
            !last_synced_fp.trim().is_empty() && local_fp == last_synced_fp;
        let initial_empty =
            local_empty && last_remote_rev == 0 && last_synced_fp.trim().is_empty();
        if !rolled_back && (local_unchanged || initial_empty) {
            ServerSyncDecision::Pull
        } else {
            ServerSyncDecision::Conflict
        }
    }
}

/// 计算当前日程与待办内容的稳定 64 位指纹（与切片顺序无关，用于变更驱动自动备份，无变更则零 IO / 零网络）。
pub fn compute_data_fingerprint(events: &[CalendarEvent], todos: &[TodoItem]) -> u64 {
    let mut sorted_events: Vec<&CalendarEvent> = events.iter().collect();
    sorted_events.sort_by(|a, b| a.id.cmp(&b.id));
    let mut sorted_todos: Vec<&TodoItem> = todos.iter().collect();
    sorted_todos.sort_by(|a, b| a.id.cmp(&b.id));
    let ev_json = serde_json::to_string(&sorted_events).unwrap_or_default();
    let td_json = serde_json::to_string(&sorted_todos).unwrap_or_default();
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
    sorted.sort_by_key(|a| std::cmp::Reverse(a.created_at_utc));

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
    let mut msg = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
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
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let prefs = AppPrefs {
            clipflow_data_dir: Some("C:\\secret\\local".to_string()),
            ..Default::default()
        };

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

    #[test]
    fn backup_envelope_screen_time_compat_tamper_missing_checksum_and_invalid_index() {
        use crate::screen_time_sync::{
            SyncCategoryEntry, SyncDaySummary,
        };

        // 1. 旧版 v1 备份（不含 screen_time / screen_time_checksum）可正常解析
        let legacy_env = build_backup_envelope(&[], &[], &AppPrefs::default(), "LegacyPC").unwrap();
        let legacy_json = serialize_backup_envelope(&legacy_env).unwrap();
        let legacy_val: serde_json::Value = serde_json::from_str(&legacy_json).unwrap();
        assert!(legacy_val.get("screen_time").is_none());
        assert!(legacy_val.get("screen_time_checksum").is_none());
        assert!(legacy_json.contains('\n'), "plain backup remains pretty-printed");
        let parsed_legacy = parse_and_verify_backup(&legacy_json).unwrap();
        assert!(parsed_legacy.screen_time.is_none());
        assert!(parsed_legacy.screen_time_checksum.is_none());

        // 2. 携带 screen_time 的新备份使用紧凑 JSON 并通过校验
        let st = ScreenTimeSyncSnapshot {
            schema_version: 1,
            exported_at: "2026-12-25T12:00:00+08:00".into(),
            source_device: "WorkPC".into(),
            categories: vec![SyncCategoryEntry {
                id: "development".into(),
                name: "开发编程".into(),
                color: 0x4C7DF0,
            }],
            apps: vec![],
            threads: vec![],
            summaries: vec![SyncDaySummary {
                d: NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
                sec: 3600,
                cats: vec![(0, 3600)],
            }],
            days: vec![],
        };
        let env = build_backup_envelope_with_screen_time(
            &[],
            &[],
            &AppPrefs::default(),
            "WorkPC",
            Some(st.clone()),
        )
        .unwrap();
        let json = serialize_backup_envelope(&env).unwrap();
        assert!(!json.contains('\n'), "screen_time envelope uses compact JSON");
        let parsed = parse_and_verify_backup(&json).unwrap();
        assert_eq!(parsed.screen_time.as_ref(), Some(&st));

        // 3. 篡改 screen_time 1 字节必须校验失败
        let tampered = json.replace("3600", "3601");
        assert!(parse_and_verify_backup(&tampered).is_err());

        // 4. 缺少 screen_time_checksum 必须失败
        let mut missing_cs = env.clone();
        missing_cs.screen_time_checksum = None;
        let missing_cs_json = serde_json::to_string(&missing_cs).unwrap();
        assert!(parse_and_verify_backup(&missing_cs_json).is_err());

        // 5. 孤立 screen_time_checksum（无 screen_time）必须失败
        let mut orphan_cs = env.clone();
        orphan_cs.screen_time = None;
        let orphan_cs_json = serde_json::to_string(&orphan_cs).unwrap();
        assert!(parse_and_verify_backup(&orphan_cs_json).is_err());

        // 6. 即使重算了校验和，非法词典下标仍必须被 validate_sync_snapshot 拒绝
        let mut bad_idx = st;
        bad_idx.summaries[0].cats = vec![(99, 3600)];
        let bad_cs = compute_screen_time_checksum(&bad_idx).unwrap();
        let mut bad_env = legacy_env;
        bad_env.screen_time = Some(bad_idx);
        bad_env.screen_time_checksum = Some(bad_cs);
        let bad_json = serde_json::to_string(&bad_env).unwrap();
        assert!(parse_and_verify_backup(&bad_json).is_err());
    }

    #[test]
    fn decide_server_sync_covers_all_seven_branches() {
        // 1. 空服务器 -> Push
        assert_eq!(
            decide_server_sync(0, 0, "fp1", "", false, false),
            ServerSyncDecision::Push
        );
        // 2. 同 rev，本地干净，无增量载荷 -> UpToDate
        assert_eq!(
            decide_server_sync(5, 5, "fp1", "fp1", false, false),
            ServerSyncDecision::UpToDate
        );
        // 3. 同 rev，本地脏（指纹变化或基线为空）-> Push
        assert_eq!(
            decide_server_sync(5, 5, "fp2", "fp1", false, false),
            ServerSyncDecision::Push
        );
        assert_eq!(
            decide_server_sync(5, 5, "fp1", "", false, false),
            ServerSyncDecision::Push
        );
        // 4. 同 rev，日历干净但屏幕时间有额外载荷 -> Push
        assert_eq!(
            decide_server_sync(5, 5, "fp1", "fp1", false, true),
            ServerSyncDecision::Push
        );
        // 5. 远端领先，本地干净或本地为空 -> Pull
        assert_eq!(
            decide_server_sync(6, 5, "fp1", "fp1", false, false),
            ServerSyncDecision::Pull
        );
        assert_eq!(
            decide_server_sync(6, 0, "fp_empty", "", true, false),
            ServerSyncDecision::Pull
        );
        // 6. 远端领先且本地也修改 -> Conflict
        assert_eq!(
            decide_server_sync(6, 5, "fp2", "fp1", false, false),
            ServerSyncDecision::Conflict
        );
        // 7. 远端回滚（remote < last_remote）即使本地干净/为空也报 Conflict
        assert_eq!(
            decide_server_sync(3, 5, "fp1", "fp1", false, false),
            ServerSyncDecision::Conflict
        );
        assert_eq!(
            decide_server_sync(3, 5, "fp1", "fp1", true, false),
            ServerSyncDecision::Conflict
        );
        // 8. 曾同步过的设备被用户清空本地数据（local_empty == true 但 last_remote_rev > 0 或 last_synced_fp 非空）-> Conflict（绝不静默复活远端删除项）
        assert_eq!(
            decide_server_sync(6, 5, "fp_empty", "fp1", true, false),
            ServerSyncDecision::Conflict
        );
        assert_eq!(
            decide_server_sync(6, 5, "fp_empty", "", true, false),
            ServerSyncDecision::Conflict
        );
        assert_eq!(
            decide_server_sync(6, 0, "fp_empty", "fp1", true, false),
            ServerSyncDecision::Conflict
        );
    }

    #[test]
    fn backup_verification_succeeds_across_schema_additions_unknown_fields_and_pretty_json() {
        let ev = CalendarEvent {
            id: "ev-cross".to_string(),
            title: "Quote \"test\" \\ backslash".to_string(),
            notes: "nested {\"data\": [1, 2, 3]}   spaces preserved".to_string(),
            start_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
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
            recurrence_rule: None,
            recurrence_parent_id: None,
            original_start_date: None,
        };
        let env = build_backup_envelope(&[ev], &[], &AppPrefs::default(), "OldPC").unwrap();
        let pretty = serde_json::to_string_pretty(&env).unwrap();
        assert!(parse_and_verify_backup(&pretty).is_ok());

        // 1. 模拟旧版 v1 备份缺少新增的 #[serde(default)] 字段（如 last_seen_announcement_version）
        let mut old_val: serde_json::Value = serde_json::from_str(&pretty).unwrap();
        old_val["data"]["prefs"]
            .as_object_mut()
            .unwrap()
            .remove("last_seen_announcement_version");
        let old_data_compact = serde_json::to_string(&old_val["data"]).unwrap();
        old_val["checksum"] = serde_json::Value::String(sha256_hex(old_data_compact.as_bytes()));
        let old_pretty = serde_json::to_string_pretty(&old_val).unwrap();
        let parsed_old = parse_and_verify_backup(&old_pretty).expect("missing default field passes");
        assert_eq!(parsed_old.data.events[0].title, "Quote \"test\" \\ backslash");
        // 篡改字符串内的空格必须导致校验失败
        let tampered_old = old_pretty.replace("spaces preserved", "spaces  preserved");
        assert!(parse_and_verify_backup(&tampered_old).is_err());

        // 2. 模拟未来版本 v1 备份携带当前未知字段
        let mut future_val: serde_json::Value = serde_json::from_str(&pretty).unwrap();
        future_val["data"]["prefs"]
            .as_object_mut()
            .unwrap()
            .insert("future_ai_setting".to_string(), serde_json::json!({ "enabled": true, "level": 3 }));
        let future_data_compact = serde_json::to_string(&future_val["data"]).unwrap();
        future_val["checksum"] =
            serde_json::Value::String(sha256_hex(future_data_compact.as_bytes()));
        let future_pretty = serde_json::to_string_pretty(&future_val).unwrap();
        assert!(parse_and_verify_backup(&future_pretty).is_ok());
        // 篡改未知字段内容仍必须被 SHA-256 拦截
        let tampered_future = future_pretty.replace("\"level\": 3", "\"level\": 4");
        assert!(parse_and_verify_backup(&tampered_future).is_err());
    }

    #[test]
    fn data_fingerprint_is_order_independent() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let mk_ev = |id: &str, title: &str| CalendarEvent {
            id: id.to_string(),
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
        let mk_td = |id: &str, title: &str| TodoItem {
            id: id.to_string(),
            title: title.to_string(),
            notes: String::new(),
            due_date: Some(d),
            priority: 1,
            color: CalendarColor::Amber,
            completed: false,
            scheduled_event_id: None,
            created_at_ms: 1_700_000_000_000,
        };
        let evs = vec![mk_ev("ev-a", "A"), mk_ev("ev-b", "B"), mk_ev("ev-c", "C")];
        let mut evs_rev = evs.clone();
        evs_rev.reverse();
        let tds = vec![mk_td("td-1", "One"), mk_td("td-2", "Two")];
        let mut tds_rev = tds.clone();
        tds_rev.reverse();

        assert_eq!(
            compute_data_fingerprint(&evs, &tds),
            compute_data_fingerprint(&evs_rev, &tds_rev)
        );

        // Existing events without advanced recurrence omit all 3 new fields (zero v1 fingerprint churn)
        let ev_json = serde_json::to_string(&evs[0]).unwrap();
        assert!(!ev_json.contains("recurrence_rule"));
        assert!(!ev_json.contains("recurrence_parent_id"));
        assert!(!ev_json.contains("original_start_date"));
    }
}
