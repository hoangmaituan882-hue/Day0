use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};

use day0_core::backup::{
    BackupEnvelope, SnapshotSlot, build_backup_envelope, parse_and_verify_backup,
    select_gfs_prune_ids, serialize_backup_envelope,
};
use day0_core::model::{AppLang, AppPrefs, CalendarEvent, TodoItem};

use crate::ui::google_sync::http_request;

const MAX_BACKUP_FILE_BYTES: u64 = 50 * 1024 * 1024;
const HEADER_PEEK_BYTES: usize = 16 * 1024;
const BACKUP_EXT: &str = "day0backup";

/// 本地自动或恢复前安全快照条目（轻量元数据，供设置面板列表展示与 GFS 轮转使用）。
#[derive(Clone, Debug)]
pub struct LocalBackupEntry {
    pub path: PathBuf,
    pub filename: String,
    pub created_at_label: String,
    pub created_at_utc: DateTime<Utc>,
    pub events_count: usize,
    pub todos_count: usize,
    pub is_safety: bool,
}

/// 待用户二次确认的恢复候选快照（支持合并恢复或整库原子回滚）。
#[derive(Clone, Debug)]
pub struct PendingBackupRestore {
    pub source_label: String,
    pub envelope: BackupEnvelope,
}

/// 备份与自托管服务器运行时状态（不持久化）。
#[derive(Default)]
pub struct BackupRuntime {
    pub busy: bool,
    /// 防重入：避免双击弹出多个重叠的原生系统文件/文件夹选择对话框
    pub dialog_open: bool,
    /// 代次号：切换数据库目录或整库恢复时递增，自动作废在途的旧库异步回调
    pub backup_gen: u64,
    pub last_fingerprint: u64,
    pub local_snapshots: Vec<LocalBackupEntry>,
    pub snapshots_open: bool,
    pub pending_restore: Option<PendingBackupRestore>,
    pub status_msg: Option<String>,
    pub error: Option<String>,
}

/// 根据活动数据库路径解析默认本地备份快照目录（与 `day0.db` 同级的 `backups/` 目录）。
pub fn default_backups_dir_for_db(db_path: &Path) -> PathBuf {
    db_path.parent().unwrap_or(Path::new(".")).join("backups")
}

/// 根据活动数据库路径与用户自定义路径解析当前生效的本地自动备份目录。
pub fn resolve_backups_dir_for_db(db_path: &Path, custom_dir: &str) -> PathBuf {
    let trimmed = custom_dir.trim();
    if trimmed.is_empty() {
        default_backups_dir_for_db(db_path)
    } else {
        PathBuf::from(trimmed)
    }
}

/// 生成并原子写入一份本地 `.day0backup` 快照至指定目录，返回 `(文件路径, 信封对象, 序列化 JSON)`。
pub fn write_local_backup_snapshot(
    dir: &Path,
    events: &[CalendarEvent],
    todos: &[TodoItem],
    prefs: &AppPrefs,
    device_name: &str,
    is_safety: bool,
) -> Result<(PathBuf, BackupEnvelope, String), String> {
    let env = build_backup_envelope(events, todos, prefs, device_name)?;
    let json = serialize_backup_envelope(&env)?;
    fs::create_dir_all(dir).map_err(|e| format!("创建备份目录失败：{e}"))?;

    let prefix = if is_safety {
        "day0-pre-restore"
    } else {
        "day0-auto"
    };
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let mut path = dir.join(format!("{prefix}-{stamp}.{BACKUP_EXT}"));
    let mut seq = 2usize;
    while path.exists() && seq < 1000 {
        path = dir.join(format!("{prefix}-{stamp}-{seq}.{BACKUP_EXT}"));
        seq += 1;
    }

    write_backup_to_path(&path, &json)?;
    Ok((path, env, json))
}

/// 扫描并按时间倒序返回指定目录的本地快照列表（优先仅读取文件头部元数据，避免反序列化完整数据载荷）。
pub fn list_local_backup_snapshots(dir: &Path) -> Vec<LocalBackupEntry> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let is_backup_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(BACKUP_EXT));
        if !is_backup_ext {
            continue;
        }
        let Some(filename) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
        else {
            continue;
        };
        let meta = match item.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let fallback_utc: DateTime<Utc> = meta
            .modified()
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(|_| Utc::now());

        let (created_at_utc, events_count, todos_count) =
            parse_snapshot_header(&path, fallback_utc);
        let created_at_label = created_at_utc
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        let is_safety = filename.contains("pre-restore");

        entries.push(LocalBackupEntry {
            path,
            filename,
            created_at_label,
            created_at_utc,
            events_count,
            todos_count,
            is_safety,
        });
    }

    entries.sort_by(|a, b| {
        b.created_at_utc
            .cmp(&a.created_at_utc)
            .then_with(|| b.filename.cmp(&a.filename))
    });
    entries
}

/// 按 GFS（祖父-父-子）轮转策略清理指定目录下的过期本地快照，返回实际删除的文件数。
pub fn prune_local_backup_snapshots(dir: &Path) -> usize {
    let entries = list_local_backup_snapshots(dir);
    if entries.is_empty() {
        return 0;
    }
    let slots: Vec<SnapshotSlot> = entries
        .iter()
        .map(|e| SnapshotSlot {
            id: e.filename.clone(),
            created_at_utc: e.created_at_utc,
            is_safety: e.is_safety,
        })
        .collect();
    let prune_ids = select_gfs_prune_ids(&slots, Utc::now());
    let mut deleted = 0usize;
    for id in prune_ids {
        if let Some(entry) = entries.iter().find(|e| e.filename == id) {
            if fs::remove_file(&entry.path).is_ok() {
                deleted += 1;
            }
        }
    }
    deleted
}

/// 原子写入备份文本至指定路径（优先写同目录临时文件后重命名覆盖，失败回退直接写入）。
pub fn write_backup_to_path(path: &Path, json: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败：{e}"))?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("backup.day0backup");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));

    let write_tmp = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        std::io::Write::write_all(&mut f, json.as_bytes())?;
        let _ = f.sync_all();
        drop(f);
        let mut last_err = None;
        for attempt in 0..3 {
            match fs::rename(&tmp_path, path) {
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

    match write_tmp {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            let _ = fs::remove_file(&tmp_path);
            fs::write(path, json.as_bytes())
                .map_err(|e| format!("写入备份文件失败：{e}（{rename_err}）"))
        }
    }
}

/// 读取并校验 `.day0backup` 文件（限制最大 50 MB，验证格式版本与 SHA-256 校验和）。
pub fn read_and_verify_backup_file(path: &Path) -> Result<BackupEnvelope, String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法读取备份文件信息：{e}"))?;
    if meta.len() > MAX_BACKUP_FILE_BYTES {
        return Err("备份文件超过 50 MB 上限".to_string());
    }
    let file = File::open(path).map_err(|e| format!("无法打开备份文件：{e}"))?;
    let mut bytes = Vec::with_capacity((meta.len() as usize).min(1024 * 1024));
    file.take(MAX_BACKUP_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取备份文件失败：{e}"))?;
    if bytes.len() as u64 > MAX_BACKUP_FILE_BYTES {
        return Err("备份文件超过 50 MB 上限".to_string());
    }
    let raw = String::from_utf8(bytes).map_err(|_| "备份文件不是有效的 UTF-8 文本".to_string())?;
    parse_and_verify_backup(&raw)
}

/// 上传备份 JSON 至自托管 `day0-server`（`POST /api/backups`），返回服务端分配的 `rev`。
pub fn upload_backup_to_server(
    server_url: &str,
    token: &str,
    body_json: &str,
) -> Result<u64, String> {
    let base = server_url.trim().trim_end_matches('/');
    let tok = token.trim();
    if base.is_empty() || tok.is_empty() {
        return Err("请先填写备份服务器地址与访问令牌".to_string());
    }
    if !base.starts_with("https://") && !base.starts_with("http://") {
        return Err("服务器地址需以 https:// 或 http:// 开头".to_string());
    }
    let url = format!("{base}/api/backups");
    let auth = format!("Bearer {tok}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "application/json; charset=utf-8"),
    ];
    let (status, resp_body) = http_request("POST", &url, &headers, Some(body_json.as_bytes()))?;
    match status {
        200 | 201 => Ok(extract_json_u64_field(&resp_body, "rev").unwrap_or(0)),
        401 | 403 => Err("访问令牌无效或无权限 (HTTP 401)".to_string()),
        413 => Err("备份体积超过服务器限制 (HTTP 413)".to_string()),
        429 => Err("请求过于频繁，请稍后重试 (HTTP 429)".to_string()),
        500..=599 => Err(format!("备份服务器内部错误 (HTTP {status})")),
        _ => Err(format!("上传备份失败 (HTTP {status})")),
    }
}

/// 从自托管 `day0-server` 拉取并校验最新备份快照（`GET /api/backups/latest`）。
pub fn fetch_latest_backup_from_server(
    server_url: &str,
    token: &str,
) -> Result<BackupEnvelope, String> {
    let base = server_url.trim().trim_end_matches('/');
    let tok = token.trim();
    if base.is_empty() || tok.is_empty() {
        return Err("请先填写备份服务器地址与访问令牌".to_string());
    }
    if !base.starts_with("https://") && !base.starts_with("http://") {
        return Err("服务器地址需以 https:// 或 http:// 开头".to_string());
    }
    let url = format!("{base}/api/backups/latest");
    let auth = format!("Bearer {tok}");
    let (status, resp_body) = http_request("GET", &url, &[("Authorization", auth.as_str())], None)?;
    match status {
        200 => parse_and_verify_backup(&resp_body),
        401 | 403 => Err("访问令牌无效或无权限 (HTTP 401)".to_string()),
        404 => Err("云端暂无可用备份 (HTTP 404)".to_string()),
        429 => Err("请求过于频繁，请稍后重试 (HTTP 429)".to_string()),
        500..=599 => Err(format!("备份服务器内部错误 (HTTP {status})")),
        _ => Err(format!("拉取云端备份失败 (HTTP {status})")),
    }
}

/// 将 Unix 秒时间戳格式化为简短的相对时间或本地日期时间文案。
pub fn format_relative_time(ts_secs: i64, lang: AppLang) -> Option<String> {
    if ts_secs <= 0 {
        return None;
    }
    let dt = DateTime::<Utc>::from_timestamp(ts_secs, 0)?;
    let diff = Utc::now().timestamp() - ts_secs;
    if diff < 60 {
        return Some(
            match lang {
                AppLang::Zh => "刚刚",
                AppLang::Ja => "たった今",
            }
            .to_string(),
        );
    }
    if diff < 3600 {
        let mins = diff / 60;
        return Some(match lang {
            AppLang::Zh => format!("{mins} 分钟前"),
            AppLang::Ja => format!("{mins}分前"),
        });
    }
    if diff < 86400 {
        let hours = diff / 3600;
        return Some(match lang {
            AppLang::Zh => format!("{hours} 小时前"),
            AppLang::Ja => format!("{hours}時間前"),
        });
    }
    Some(
        dt.with_timezone(&Local)
            .format("%m/%d %H:%M")
            .to_string(),
    )
}

/// 弹出 Windows 现代原生文件夹选择对话框（Vista+ `IFileOpenDialog` + `FOS_PICKFOLDERS`）。
#[cfg(windows)]
pub fn pick_folder_path(title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    pick_folder_path_win(title, initial_dir)
}

#[cfg(not(windows))]
pub fn pick_folder_path(_title: &str, _initial_dir: Option<&Path>) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
mod win_folder_dialog {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // CLSID_FileOpenDialog = {DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}
    const CLSID_FILE_OPEN_DIALOG: Guid = Guid {
        data1: 0xDC1C_5A9C,
        data2: 0xE88A,
        data3: 0x4DDE,
        data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    };
    // IID_IFileOpenDialog = {D57C7288-D4AD-4768-BE02-9D969532D960}
    const IID_IFILE_OPEN_DIALOG: Guid = Guid {
        data1: 0xD57C_7288,
        data2: 0xD4AD,
        data3: 0x4768,
        data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
    };
    // IID_IShellItem = {43826D1E-E718-42EE-BC55-A1E261C37BFE}
    const IID_ISHELL_ITEM: Guid = Guid {
        data1: 0x4382_6D1E,
        data2: 0xE718,
        data3: 0x42EE,
        data4: [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    };

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const CLSCTX_INPROC_SERVER: u32 = 0x1;
    const FOS_NOCHANGEDIR: u32 = 0x0000_0008;
    const FOS_PICKFOLDERS: u32 = 0x0000_0020;
    const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
    const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn CoTaskMemFree(pv: *mut c_void);
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHCreateItemFromParsingName(
            psz_path: *const u16,
            pbc: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    unsafe fn vtable_entry(obj: *mut c_void, slot: usize) -> *const c_void {
        unsafe {
            let vtbl = *(obj as *const *const *const c_void);
            *vtbl.add(slot)
        }
    }

    unsafe fn release_com(obj: *mut c_void) {
        if !obj.is_null() {
            unsafe {
                let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(vtable_entry(obj, 2));
                f(obj);
            }
        }
    }

    pub(super) fn pick_folder(title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
        unsafe {
            let init_hr = CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            );
            let should_uninit = init_hr == S_OK || init_hr == S_FALSE;
            let result = pick_folder_inner(title, initial_dir);
            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    unsafe fn pick_folder_inner(title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
        unsafe {
            let mut dialog: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_FILE_OPEN_DIALOG,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_OPEN_DIALOG,
                &mut dialog,
            );
            if hr < 0 || dialog.is_null() {
                return None;
            }

            let out = (|| -> Option<PathBuf> {
                // Slot 10: GetOptions, Slot 9: SetOptions
                let get_opts: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                    std::mem::transmute(vtable_entry(dialog, 10));
                let set_opts: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
                    std::mem::transmute(vtable_entry(dialog, 9));
                let mut opts: u32 = 0;
                if get_opts(dialog, &mut opts) < 0 {
                    return None;
                }
                let next_opts =
                    opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
                if set_opts(dialog, next_opts) < 0 {
                    return None;
                }

                // Slot 17: SetTitle
                if !title.is_empty() {
                    let title_w: Vec<u16> =
                        title.encode_utf16().chain(std::iter::once(0)).collect();
                    let set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
                        std::mem::transmute(vtable_entry(dialog, 17));
                    let _ = set_title(dialog, title_w.as_ptr());
                }

                // Slot 12: SetFolder (navigate to current directory if it exists)
                if let Some(dir) = initial_dir.filter(|d| d.is_dir()) {
                    let dir_w: Vec<u16> = dir
                        .to_string_lossy()
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let mut folder_item: *mut c_void = null_mut();
                    let sh_hr = SHCreateItemFromParsingName(
                        dir_w.as_ptr(),
                        null_mut(),
                        &IID_ISHELL_ITEM,
                        &mut folder_item,
                    );
                    if sh_hr >= 0 && !folder_item.is_null() {
                        let set_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
                            std::mem::transmute(vtable_entry(dialog, 12));
                        let _ = set_folder(dialog, folder_item);
                        release_com(folder_item);
                    }
                }

                // Slot 3: Show
                let show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
                    std::mem::transmute(vtable_entry(dialog, 3));
                if show(dialog, null_mut()) < 0 {
                    return None;
                }

                // Slot 20: GetResult -> IShellItem
                let get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                    std::mem::transmute(vtable_entry(dialog, 20));
                let mut item: *mut c_void = null_mut();
                if get_result(dialog, &mut item) < 0 || item.is_null() {
                    return None;
                }

                // IShellItem Slot 5: GetDisplayName
                let get_name: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32 =
                    std::mem::transmute(vtable_entry(item, 5));
                let mut raw_ptr: *mut u16 = null_mut();
                let name_hr = get_name(item, SIGDN_FILESYSPATH, &mut raw_ptr);
                release_com(item);
                if name_hr < 0 || raw_ptr.is_null() {
                    return None;
                }

                let mut len = 0usize;
                while *raw_ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(raw_ptr, len);
                let chosen = String::from_utf16_lossy(slice);
                CoTaskMemFree(raw_ptr.cast::<c_void>());
                let trimmed = chosen.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                }
            })();

            release_com(dialog);
            let _ = null::<u16>();
            out
        }
    }

    #[cfg(test)]
    pub(super) fn can_instantiate_dialog() -> bool {
        unsafe {
            let init_hr = CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            );
            let should_uninit = init_hr == S_OK || init_hr == S_FALSE;
            let mut dialog: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_FILE_OPEN_DIALOG,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_OPEN_DIALOG,
                &mut dialog,
            );
            let ok = hr >= 0 && !dialog.is_null();
            release_com(dialog);
            if should_uninit {
                CoUninitialize();
            }
            ok
        }
    }
}

#[cfg(windows)]
fn pick_folder_path_win(title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    win_folder_dialog::pick_folder(title, initial_dir)
}

/// 弹出 Windows 原生“另存为”对话框选择 `.day0backup` 导出路径。
#[cfg(windows)]
pub fn pick_backup_save_path(default_name: &str) -> Option<PathBuf> {
    run_file_dialog(default_name, true)
}

#[cfg(not(windows))]
pub fn pick_backup_save_path(_default_name: &str) -> Option<PathBuf> {
    None
}

/// 弹出 Windows 原生“打开文件”对话框选择 `.day0backup` 恢复文件。
#[cfg(windows)]
pub fn pick_backup_open_path() -> Option<PathBuf> {
    run_file_dialog("", false)
}

#[cfg(not(windows))]
pub fn pick_backup_open_path() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn run_file_dialog(default_name: &str, is_save: bool) -> Option<PathBuf> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct OPENFILENAMEW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *const c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetSaveFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;

    let filter: Vec<u16> = "Day0 Backup (*.day0backup)\0*.day0backup\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let def_ext: Vec<u16> = "day0backup\0".encode_utf16().collect();

    let mut file_buf = vec![0u16; 4096];
    if !default_name.is_empty() {
        let initial: Vec<u16> = default_name.encode_utf16().collect();
        let n = initial.len().min(file_buf.len().saturating_sub(1));
        file_buf[..n].copy_from_slice(&initial[..n]);
    }

    let flags = if is_save {
        OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    } else {
        OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };

    let mut ofn = OPENFILENAMEW {
        l_struct_size: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwnd_owner: null_mut(),
        h_instance: null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: null(),
        lpstr_title: null(),
        flags,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext.as_ptr(),
        l_cust_data: 0,
        lpfn_hook: null(),
        lp_template_name: null(),
        pv_reserved: null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };

    let ok = unsafe {
        if is_save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }

    let end = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let path_str = String::from_utf16_lossy(&file_buf[..end]);
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// 轻量扫描 `.day0backup` 头部字段（无额外 `serde_json` 依赖，避免拉取全量载荷）。
fn parse_snapshot_header(path: &Path, fallback_utc: DateTime<Utc>) -> (DateTime<Utc>, usize, usize) {
    let Ok(file) = File::open(path) else {
        return (fallback_utc, 0, 0);
    };
    let mut buf = Vec::with_capacity(HEADER_PEEK_BYTES.min(4096));
    if file
        .take(HEADER_PEEK_BYTES as u64)
        .read_to_end(&mut buf)
        .is_err()
    {
        return (fallback_utc, 0, 0);
    }
    let head = String::from_utf8_lossy(&buf);
    let created_at_utc = extract_json_str_field(&head, "exported_at")
        .and_then(|s| DateTime::parse_from_rfc3339(s.trim()).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(fallback_utc);
    let events_count = extract_json_u64_field(&head, "events_count").unwrap_or(0) as usize;
    let todos_count = extract_json_u64_field(&head, "todos_count").unwrap_or(0) as usize;
    (created_at_utc, events_count, todos_count)
}

fn find_json_field_value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search_from = 0usize;
    while let Some(rel) = json[search_from..].find(&needle) {
        let key_end = search_from + rel + needle.len();
        let rest = json[key_end..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            return Some(after_colon.trim_start());
        }
        search_from = key_end;
    }
    None
}

fn extract_json_str_field(json: &str, key: &str) -> Option<String> {
    let val = find_json_field_value(json, key)?;
    let mut chars = val.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_json_u64_field(json: &str, key: &str) -> Option<u64> {
    let val = find_json_field_value(json, key)?;
    let digits_len = val.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    val[..digits_len].parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_backups_dir_uses_custom_or_default() {
        let db = Path::new("C:\\Data\\Day0\\day0.db");
        let custom = resolve_backups_dir_for_db(db, "  D:\\Day0Backups  ");
        assert_eq!(custom, PathBuf::from("D:\\Day0Backups"));
        assert_eq!(
            resolve_backups_dir_for_db(db, "   "),
            PathBuf::from("C:\\Data\\Day0\\backups")
        );
    }

    #[cfg(windows)]
    #[test]
    fn win_folder_dialog_com_instantiates() {
        assert!(win_folder_dialog::can_instantiate_dialog());
    }
}
