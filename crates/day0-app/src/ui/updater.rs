use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration as StdDuration, Instant};

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px, rgb,
};
use gpui_kit_assets::IconName;

use day0_core::backup::sha256_hex;
use day0_core::updater::{
    GITHUB_LATEST_RELEASE_API, GITHUB_RELEASES_URL, ReleaseInfo, ReleaseNoteBlock,
    bundled_release_notes, is_newer_version, is_trusted_download_url, parse_github_release_json,
    parse_release_notes,
};

use crate::assets::APP_ICON_ASSET;
use crate::kit::scroll::ScrollableElement;
use crate::kit::{Icon, StyledExt, h_flex, v_flex};
use crate::palette::Day0Palette;
use crate::ui::app::Day0App;
use crate::ui::glass::{glass_panel_shadows, render_glass_top_rim};
use crate::ui::google_sync::http_request_with_redirects;
use crate::ui::i18n::UiText;
use crate::ui::motion::{SPRING_REEL, smoothstep};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 自动更新弹窗展示模式：新版本更新提示 vs 当前版本更新公告（What's New）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdateModalMode {
    #[default]
    WhatsNew,
    UpdateAvailable,
}

/// 自动更新运行时状态机（零持久化、关闭自动检查时零网络请求）。
#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        info: ReleaseInfo,
        downloaded: u64,
        total: u64,
    },
    Installing {
        info: ReleaseInfo,
    },
    Error(String),
}

#[derive(Default)]
pub struct UpdateRuntime {
    pub status: UpdateStatus,
    pub latest_release: Option<ReleaseInfo>,
    pub modal_open: bool,
    pub modal_mode: UpdateModalMode,
    pub last_checked_at: Option<Instant>,
    pub check_gen: u64,
    pub download_gen: u64,
    pub download_cancel: Option<Arc<AtomicBool>>,
}

impl UpdateRuntime {
    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking
                | UpdateStatus::Downloading { .. }
                | UpdateStatus::Installing { .. }
        )
    }

    pub fn is_installing(&self) -> bool {
        matches!(self.status, UpdateStatus::Installing { .. })
    }

    pub fn available_info(&self) -> Option<&ReleaseInfo> {
        match &self.status {
            UpdateStatus::Available(info)
            | UpdateStatus::Downloading { info, .. }
            | UpdateStatus::Installing { info } => Some(info),
            _ => None,
        }
    }

    pub fn has_unskipped_update(&self, skipped: &str) -> bool {
        self.available_info()
            .is_some_and(|info| skipped.trim().is_empty() || info.version != skipped.trim())
    }
}

/// 启动时静默清理上一次自动更新残留的 `.old` 备份文件。
pub fn cleanup_stale_update_artifacts() {
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe() {
            let mut old = exe.into_os_string();
            old.push(".old");
            let old_path = PathBuf::from(old);
            if old_path.exists() {
                let _ = fs::remove_file(&old_path);
            }
        }
    }
}

fn fetch_latest_github_release() -> Result<ReleaseInfo, String> {
    let ua = format!("Day0/{CURRENT_VERSION}");
    let (status, _final_url, body) = http_request_with_redirects(
        "GET",
        GITHUB_LATEST_RELEASE_API,
        &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
            ("User-Agent", ua.as_str()),
        ],
        None,
    )?;
    if status == 404 {
        return Err("GitHub 仓库尚无正式 Release".to_string());
    }
    if status == 403 {
        return Err("GitHub API 速率受限，请稍后重试".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("检查更新失败 (HTTP {status})"));
    }
    parse_github_release_json(&body)
}

fn format_bytes_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

#[cfg(windows)]
fn download_file_winhttp(
    url: &str,
    dest_path: &Path,
    downloaded: &Arc<AtomicU64>,
    total: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    let mut cur_url = url.to_string();
    for _hop in 0..8 {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消下载".to_string());
        }
        if !is_trusted_download_url(&cur_url) {
            return Err("下载链接未通过安全域名校验".to_string());
        }
        match download_once_winhttp(&cur_url, dest_path, downloaded, total, cancel)? {
            DownloadStep::Done => return Ok(()),
            DownloadStep::Redirect(next) => {
                cur_url = resolve_redirect_url(&cur_url, &next);
            }
        }
    }
    Err("下载重定向次数过多".to_string())
}

#[cfg(windows)]
enum DownloadStep {
    Done,
    Redirect(String),
}

#[cfg(windows)]
fn resolve_redirect_url(base: &str, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_string();
    }
    if location.starts_with("//") {
        return format!("https:{location}");
    }
    let origin = day0_core::icloud_cal::extract_origin(base);
    if location.starts_with('/') {
        format!("{origin}{location}")
    } else {
        format!("{origin}/{location}")
    }
}

#[cfg(windows)]
fn download_once_winhttp(
    url: &str,
    dest_path: &Path,
    downloaded: &Arc<AtomicU64>,
    total: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> Result<DownloadStep, String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HInternet = *mut c_void;
    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_LOCATION: u32 = 33;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: u32,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSetTimeouts(
            h_internet: HInternet,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> i32;
        fn WinHttpSetOption(
            h_internet: HInternet,
            dw_option: u32,
            lp_buffer: *const c_void,
            dw_buffer_length: u32,
        ) -> i32;
        fn WinHttpConnect(
            h_session: HInternet,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            h_connect: HInternet,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> HInternet;
        fn WinHttpSendRequest(
            h_request: HInternet,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *mut c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            h_request: HInternet,
            dw_info_level: u32,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut u32,
            lpdw_index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(
            h_request: HInternet,
            lpdw_number_of_bytes_available: *mut u32,
        ) -> i32;
        fn WinHttpReadData(
            h_request: HInternet,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> i32;
        fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
    }

    struct HandleGuard(HInternet);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let trimmed_url = url.trim();
    if trimmed_url.contains('\\')
        || trimmed_url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("下载地址格式无效".to_string());
    }
    let rest = trimmed_url
        .strip_prefix("https://")
        .ok_or_else(|| "仅支持 HTTPS 下载地址".to_string())?;
    let rest_no_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path_owned) = match rest_no_frag.find(['/', '?']) {
        Some(idx) => {
            let tail = &rest_no_frag[idx..];
            let p = if tail.starts_with('/') {
                tail.to_string()
            } else {
                format!("/{tail}")
            };
            (&rest_no_frag[..idx], p)
        }
        None => (rest_no_frag, "/".to_string()),
    };
    let path = path_owned.as_str();
    if authority.is_empty() || authority.contains('@') {
        return Err("下载地址格式无效".to_string());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p == "443" => (h, 443u16),
        Some(_) => return Err("仅支持 HTTPS 默认端口下载".to_string()),
        None => (authority, 443u16),
    };

    let agent = to_wide(&format!("Day0/{CURRENT_VERSION}"));
    let mut session_raw = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    };
    if session_raw.is_null() {
        session_raw = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        };
    }
    if session_raw.is_null() {
        return Err("无法初始化网络会话".to_string());
    }
    let session = HandleGuard(session_raw);
    unsafe {
        WinHttpSetTimeouts(session.0, 15_000, 20_000, 30_000, 60_000);
    }

    let host_w = to_wide(host);
    let connect_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) };
    if connect_raw.is_null() {
        return Err("无法连接到 GitHub 下载节点".to_string());
    }
    let connect = HandleGuard(connect_raw);

    let verb_w = to_wide("GET");
    let path_w = to_wide(path);
    let request_raw = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request_raw.is_null() {
        return Err("创建下载请求失败".to_string());
    }
    let request = HandleGuard(request_raw);

    let no_redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&no_redirect as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let hdrs = to_wide("Accept: application/octet-stream\r\n");
    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            hdrs.as_ptr(),
            (hdrs.len() - 1) as u32,
            null_mut(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err("发送下载请求失败，请检查网络连接".to_string());
    }
    if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
        return Err("等待下载响应超时".to_string());
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast::<c_void>(),
            &mut status_size,
            null_mut(),
        );
    }

    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let mut loc_buf = vec![0u16; 2048];
        let mut loc_bytes = (loc_buf.len() * 2) as u32;
        let ok_loc = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                loc_buf.as_mut_ptr().cast::<c_void>(),
                &mut loc_bytes,
                null_mut(),
            )
        };
        if ok_loc != 0 && loc_bytes > 0 {
            let char_len = (loc_bytes as usize / 2).min(loc_buf.len());
            let loc = String::from_utf16_lossy(&loc_buf[..char_len])
                .trim_end_matches('\0')
                .to_string();
            if !loc.is_empty() {
                return Ok(DownloadStep::Redirect(loc));
            }
        }
        return Err("下载跳转地址为空".to_string());
    }

    if !(200..300).contains(&status_code) {
        return Err(format!("下载失败 (HTTP {status_code})"));
    }

    let mut len_buf = vec![0u16; 64];
    let mut len_bytes = (len_buf.len() * 2) as u32;
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            null(),
            len_buf.as_mut_ptr().cast::<c_void>(),
            &mut len_bytes,
            null_mut(),
        )
    } != 0
        && len_bytes > 0
    {
        let chars = (len_bytes as usize / 2).min(len_buf.len());
        let s = String::from_utf16_lossy(&len_buf[..chars]);
        if let Ok(parsed) = s.trim_end_matches('\0').trim().parse::<u64>() {
            if parsed > 0 {
                total.store(parsed, Ordering::Release);
            }
        }
    }

    let mut file = File::create(dest_path).map_err(|e| format!("创建临时安装包失败：{e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut written_total: u64 = 0;

    loop {
        if cancel.load(Ordering::Acquire) {
            drop(file);
            let _ = fs::remove_file(dest_path);
            return Err("已取消下载".to_string());
        }
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            return Err("下载流中断".to_string());
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as u32;
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast::<c_void>(),
                to_read,
                &mut read,
            )
        } == 0
        {
            return Err("读取下载数据失败".to_string());
        }
        if read == 0 {
            break;
        }
        file.write_all(&buf[..read as usize])
            .map_err(|e| format!("写入更新包失败：{e}"))?;
        written_total = written_total.saturating_add(read as u64);
        downloaded.store(written_total, Ordering::Release);
    }

    file.flush().map_err(|e| format!("落盘更新包失败：{e}"))?;
    if written_total == 0 {
        return Err("下载内容为空".to_string());
    }
    Ok(DownloadStep::Done)
}

#[cfg(not(windows))]
fn download_file_winhttp(
    _url: &str,
    _dest_path: &Path,
    _downloaded: &Arc<AtomicU64>,
    _total: &Arc<AtomicU64>,
    _cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    Err("当前平台请从 GitHub 页面下载更新".to_string())
}

/// 下载、校验 SHA-256 并解压新版本 `day0.exe`，返回 `(staging_dir, new_exe_path)`。
fn download_and_stage_update(
    info: &ReleaseInfo,
    req_gen: u64,
    downloaded: &Arc<AtomicU64>,
    total: &Arc<AtomicU64>,
    cancel: &Arc<AtomicBool>,
) -> Result<(PathBuf, PathBuf), String> {
    let url = info
        .download_url
        .as_deref()
        .ok_or_else(|| "当前版本未附带 Windows 安装包，请前往 GitHub 下载".to_string())?;
    let asset_name = info
        .asset_name
        .as_deref()
        .unwrap_or("day0-windows-x86_64.zip");

    // 提前检测当前程序目录是否可写，避免下载完成后才发现无权限替换
    let current_exe =
        std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "无法解析当前程序目录".to_string())?;
    let probe = exe_dir.join(format!(".day0-update-probe-{}", std::process::id()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
        }
        Err(_) => {
            return Err("安装目录无写入权限，请点击 GitHub 手动下载覆盖".to_string());
        }
    }

    let safe_tag: String = info
        .tag_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let staging_dir = std::env::temp_dir().join(format!("day0-update-{safe_tag}-{req_gen}"));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir).map_err(|e| format!("创建临时更新目录失败：{e}"))?;

    let part_path = staging_dir.join(format!("{asset_name}.part"));
    let final_path = staging_dir.join(asset_name);

    download_file_winhttp(url, &part_path, downloaded, total, cancel)?;
    if cancel.load(Ordering::Acquire) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("已取消下载".to_string());
    }
    fs::rename(&part_path, &final_path).map_err(|e| format!("整理更新包失败：{e}"))?;

    if let Some(expected_sha) = info.sha256.as_deref() {
        let raw = fs::read(&final_path).map_err(|e| format!("读取更新包校验失败：{e}"))?;
        let actual_sha = sha256_hex(&raw);
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err("更新包 SHA-256 校验不匹配，已中止安装".to_string());
        }
    }

    let staged_exe = if asset_name.to_ascii_lowercase().ends_with(".zip") {
        let extract_dir = staging_dir.join("extracted");
        fs::create_dir_all(&extract_dir).map_err(|e| format!("创建解压目录失败：{e}"))?;
        extract_zip_windows(&final_path, &extract_dir)?;
        find_extracted_exe(&extract_dir)
            .ok_or_else(|| "更新压缩包内未找到 day0.exe".to_string())?
    } else {
        final_path
    };

    let meta = fs::metadata(&staged_exe).map_err(|e| format!("检查新版本程序失败：{e}"))?;
    if meta.len() < 1_000_000 {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("解压后的更新程序体积异常，已中止安装".to_string());
    }

    Ok((staging_dir, staged_exe))
}

#[cfg(windows)]
fn extract_zip_windows(zip_path: &Path, extract_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    // 优先使用 Windows 10/11 原生 System32\tar.exe（毫秒级解压、零 PowerShell 启动开销）
    let tar_ok = std::process::Command::new("tar.exe")
        .arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(extract_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success());
    if tar_ok {
        return Ok(());
    }

    // 回退 PowerShell Expand-Archive
    let zip_escaped = zip_path.to_string_lossy().replace('\'', "''");
    let dir_escaped = extract_dir.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!(
        "Expand-Archive -LiteralPath '{zip_escaped}' -DestinationPath '{dir_escaped}' -Force"
    );
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("解压更新包失败：{e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("解压更新压缩包失败".to_string())
    }
}

#[cfg(not(windows))]
fn extract_zip_windows(_zip_path: &Path, _extract_dir: &Path) -> Result<(), String> {
    Err("仅支持在 Windows 上自动解压替换".to_string())
}

fn find_extracted_exe(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("day0.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("day0.exe"))
        {
            return Some(path);
        }
        if path.is_dir() {
            let nested = path.join("day0.exe");
            if nested.is_file() {
                return Some(nested);
            }
        }
    }
    None
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn ps_utf8_path_expr(s: &str) -> String {
    let b64 = base64_encode(s.as_bytes());
    format!("[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{b64}'))")
}

fn encode_powershell_utf16le_base64(script: &str) -> String {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64_encode(&bytes)
}

fn build_windows_swap_ps_script(
    pid: u32,
    staged_exe: &Path,
    current_exe: &Path,
    staging_dir: &Path,
) -> String {
    let src_expr = ps_utf8_path_expr(&staged_exe.to_string_lossy());
    let dst_raw = current_exe.to_string_lossy();
    let dst_expr = ps_utf8_path_expr(&dst_raw);
    let bak_expr = ps_utf8_path_expr(&format!("{dst_raw}.old"));
    let stg_expr = ps_utf8_path_expr(&staging_dir.to_string_lossy());

    format!(
        "$ErrorActionPreference = 'Stop'\n\
        $targetPid = {pid}\n\
        $src = {src_expr}\n\
        $dst = {dst_expr}\n\
        $bak = {bak_expr}\n\
        $stg = {stg_expr}\n\
        for ($i = 0; $i -lt 120; $i++) {{\n\
            if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) {{ break }}\n\
            Start-Sleep -Milliseconds 500\n\
        }}\n\
        $moved = $false\n\
        try {{\n\
            if (Test-Path -LiteralPath $bak) {{\n\
                Remove-Item -LiteralPath $bak -Force -ErrorAction SilentlyContinue\n\
            }}\n\
            for ($j = 0; $j -lt 10; $j++) {{\n\
                try {{\n\
                    Move-Item -LiteralPath $dst -Destination $bak -Force\n\
                    $moved = $true\n\
                    break\n\
                }} catch {{\n\
                    if ($j -eq 9) {{ throw }}\n\
                    Start-Sleep -Milliseconds 250\n\
                }}\n\
            }}\n\
            Copy-Item -LiteralPath $src -Destination $dst -Force\n\
        }} catch {{\n\
            if ($moved -and (Test-Path -LiteralPath $bak)) {{\n\
                if (Test-Path -LiteralPath $dst) {{\n\
                    Remove-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue\n\
                }}\n\
                Move-Item -LiteralPath $bak -Destination $dst -Force -ErrorAction SilentlyContinue\n\
            }}\n\
            exit 1\n\
        }}\n\
        Start-Process -FilePath $dst\n\
        Start-Sleep -Seconds 2\n\
        Remove-Item -LiteralPath $bak -Force -ErrorAction SilentlyContinue\n\
        Remove-Item -LiteralPath $stg -Recurse -Force -ErrorAction SilentlyContinue\n"
    )
}

/// 通过 UTF-16LE Base64 PowerShell 隐藏进程在当前进程退出后原子覆盖 `day0.exe` 并自动重启。
#[cfg(windows)]
fn launch_windows_swap_script(staging_dir: &Path, staged_exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    let pid = std::process::id();
    let script = build_windows_swap_ps_script(pid, staged_exe, &current_exe, staging_dir);
    let encoded = encode_powershell_utf16le_base64(&script);

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动更新安装进程失败：{e}"))?;

    Ok(())
}

#[cfg(not(windows))]
fn launch_windows_swap_script(_staging_dir: &Path, _staged_exe: &Path) -> Result<(), String> {
    Err("当前平台请从 GitHub 页面手动安装更新".to_string())
}

impl Day0App {
    /// 后台向 GitHub Releases 检查最新版本；`manual == false` 时仅对未跳过的新版本弹窗。
    pub(crate) fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.updater.is_busy() {
            return;
        }
        self.updater.check_gen = self.updater.check_gen.wrapping_add(1);
        let req_gen = self.updater.check_gen;
        self.updater.status = UpdateStatus::Checking;
        self.updater.last_checked_at = Some(Instant::now());
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { fetch_latest_github_release() })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.updater.check_gen != req_gen {
                    return;
                }
                let txt = UiText::of(this.prefs.lang);
                match res {
                    Ok(info) => {
                        let is_newer = is_newer_version(CURRENT_VERSION, &info.version);
                        this.updater.latest_release = Some(info.clone());
                        if is_newer {
                            let skipped = this.prefs.skipped_update_version.trim();
                            let is_skipped = !skipped.is_empty() && skipped == info.version;
                            this.updater.status = UpdateStatus::Available(info);
                            if manual
                                || (!is_skipped
                                    && !this.onboarding_open
                                    && !this.is_conflict_sheet_open()
                                    && this.draft.is_none()
                                    && this.nl_mode != crate::ui::nl_composer::NlMode::Composing)
                            {
                                this.updater.modal_mode = UpdateModalMode::UpdateAvailable;
                                this.updater.modal_open = true;
                            }
                        } else {
                            this.updater.status = UpdateStatus::UpToDate;
                            if manual {
                                this.flash_hint(txt.update_up_to_date, cx);
                            }
                        }
                    }
                    Err(err) => {
                        if manual {
                            this.updater.status = UpdateStatus::Error(err);
                        } else {
                            // 静默自动检查失败时不打扰用户，退回 Idle
                            this.updater.status = UpdateStatus::Idle;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开更新公告弹窗（若有可用新版本则进入更新模式，否则展示当前版本的更新公告）。
    pub(crate) fn open_update_modal(&mut self, prefer_whats_new: bool, cx: &mut Context<Self>) {
        if !prefer_whats_new && self.updater.available_info().is_some() {
            self.updater.modal_mode = UpdateModalMode::UpdateAvailable;
        } else {
            self.updater.modal_mode = UpdateModalMode::WhatsNew;
        }
        self.updater.modal_open = true;
        cx.notify();
    }

    /// 关闭更新/公告弹窗，并记录已读当前版本公告（不再自动重复弹出）。
    pub(crate) fn close_update_modal(&mut self, cx: &mut Context<Self>) {
        if self.updater.is_installing() {
            return;
        }
        if self.updater.modal_open {
            self.updater.modal_open = false;
            if self.updater.modal_mode == UpdateModalMode::WhatsNew
                && self.prefs.last_seen_announcement_version != CURRENT_VERSION
            {
                self.prefs.last_seen_announcement_version = CURRENT_VERSION.to_string();
                self.store.save_prefs(&self.prefs);
            }
            cx.notify();
        }
    }

    /// 跳过当前检测到的远端新版本，后续自动检查不再弹窗提醒。
    pub(crate) fn skip_available_update(&mut self, cx: &mut Context<Self>) {
        if let Some(info) = self.updater.available_info().cloned() {
            self.prefs.skipped_update_version = info.version;
            self.store.save_prefs(&self.prefs);
        }
        self.updater.modal_open = false;
        cx.notify();
    }

    /// 取消正在进行的更新下载。
    pub(crate) fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        self.updater.download_gen = self.updater.download_gen.wrapping_add(1);
        if let Some(flag) = self.updater.download_cancel.take() {
            flag.store(true, Ordering::Release);
        }
        if let UpdateStatus::Downloading { info, .. } = &self.updater.status {
            self.updater.status = UpdateStatus::Available(info.clone());
        }
        cx.notify();
    }

    /// 从 GitHub 下载新版本安装包、校验 SHA-256、刷盘 SQLite 并安全重启升级。
    pub(crate) fn start_update_download(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.updater.available_info().cloned() else {
            return;
        };
        if matches!(
            self.updater.status,
            UpdateStatus::Downloading { .. } | UpdateStatus::Installing { .. }
        ) {
            return;
        }

        self.updater.download_gen = self.updater.download_gen.wrapping_add(1);
        let req_gen = self.updater.download_gen;
        let cancel = Arc::new(AtomicBool::new(false));
        let downloaded = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(info.asset_size));
        self.updater.download_cancel = Some(Arc::clone(&cancel));
        self.updater.status = UpdateStatus::Downloading {
            info: info.clone(),
            downloaded: 0,
            total: info.asset_size,
        };
        cx.notify();

        let done_flag = Arc::new(AtomicBool::new(false));

        // 80ms 轻量进度轮询（仅在下载期间存活，下载结束立即退出）
        let dl_poll = Arc::clone(&downloaded);
        let tot_poll = Arc::clone(&total);
        let done_poll = Arc::clone(&done_flag);
        cx.spawn(async move |weak, cx| {
            while !done_poll.load(Ordering::Acquire) {
                cx.background_executor()
                    .timer(StdDuration::from_millis(80))
                    .await;
                if done_poll.load(Ordering::Acquire) {
                    break;
                }
                let d = dl_poll.load(Ordering::Acquire);
                let t = tot_poll.load(Ordering::Acquire);
                let keep_polling = weak
                    .update(cx, |this, cx| {
                        if this.updater.download_gen != req_gen {
                            return false;
                        }
                        if let UpdateStatus::Downloading {
                            downloaded, total, ..
                        } = &mut this.updater.status
                        {
                            if *downloaded != d || *total != t {
                                *downloaded = d;
                                *total = t;
                                cx.notify();
                            }
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
            }
        })
        .detach();

        let dl_bg = Arc::clone(&downloaded);
        let tot_bg = Arc::clone(&total);
        let cancel_bg = Arc::clone(&cancel);
        let info_bg = info.clone();
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    download_and_stage_update(&info_bg, req_gen, &dl_bg, &tot_bg, &cancel_bg)
                })
                .await;
            done_flag.store(true, Ordering::Release);

            let _ = weak.update(cx, |this, cx| {
                if this.updater.download_gen != req_gen {
                    if let Ok((staging_dir, _)) = result {
                        let _ = fs::remove_dir_all(&staging_dir);
                    }
                    return;
                }
                this.updater.download_cancel = None;
                if cancel.load(Ordering::Acquire) {
                    if let Ok((staging_dir, _)) = result {
                        let _ = fs::remove_dir_all(&staging_dir);
                    }
                    this.updater.status = UpdateStatus::Available(info);
                    cx.notify();
                    return;
                }
                match result {
                    Ok((staging_dir, staged_exe)) => {
                        this.updater.status = UpdateStatus::Installing { info: info.clone() };
                        cx.notify();

                        // 在退出前强制刷完异步 SQLite 写入队列，保证零数据丢失
                        this.store.flush();

                        match launch_windows_swap_script(&staging_dir, &staged_exe) {
                            Ok(()) => {
                                cx.quit();
                            }
                            Err(err) => {
                                this.updater.status = UpdateStatus::Error(err);
                                cx.notify();
                            }
                        }
                    }
                    Err(err) => {
                        this.updater.status = UpdateStatus::Error(err);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 渲染居中 macOS 风格「软件更新 / 更新公告」浮层。
    pub(crate) fn render_update_modal(
        &self,
        open_t: f32,
        pal: Day0Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.prefs.lang;
        let txt = UiText::of(lang);
        let dark = self.prefs.dark_mode;
        let reduce = cx.reduce_motion();
        let t = if reduce {
            if self.updater.modal_open { 1.0 } else { 0.0 }
        } else {
            open_t.clamp(0.0, 1.0)
        };
        let glass = self.is_glass();
        let g = pal.glass(dark);
        let accent: gpui::Hsla = rgb(0xEA580C).into();

        let (bundled_title, bundled_body) = bundled_release_notes(lang);
        let mode = self.updater.modal_mode;

        let (title_text, badge_text, date_text, notes_md, github_url) = match mode {
            UpdateModalMode::UpdateAvailable => {
                if let Some(info) = self.updater.available_info() {
                    let body = if info.body.trim().is_empty() {
                        bundled_body.to_string()
                    } else {
                        info.body.clone()
                    };
                    (
                        info.title.clone(),
                        format!("v{CURRENT_VERSION} → v{}", info.version),
                        info.published_date.clone(),
                        body,
                        info.html_url.clone(),
                    )
                } else {
                    (
                        bundled_title.to_string(),
                        format!("v{CURRENT_VERSION}"),
                        String::new(),
                        bundled_body.to_string(),
                        GITHUB_RELEASES_URL.to_string(),
                    )
                }
            }
            UpdateModalMode::WhatsNew => {
                let matching_remote = self
                    .updater
                    .latest_release
                    .as_ref()
                    .filter(|r| r.version == CURRENT_VERSION && !r.body.trim().is_empty());
                if let Some(info) = matching_remote {
                    (
                        info.title.clone(),
                        format!("v{CURRENT_VERSION}"),
                        info.published_date.clone(),
                        info.body.clone(),
                        info.html_url.clone(),
                    )
                } else {
                    (
                        bundled_title.to_string(),
                        format!("v{CURRENT_VERSION}"),
                        String::new(),
                        bundled_body.to_string(),
                        format!("{GITHUB_RELEASES_URL}/tag/v{CURRENT_VERSION}"),
                    )
                }
            }
        };

        let blocks = parse_release_notes(&notes_md);
        let card_bg = if glass {
            g.popover_bg
        } else {
            pal.bg_elevated
        };
        let card_border = if glass {
            g.border
        } else if dark {
            gpui::white().alpha(0.10)
        } else {
            pal.border
        };
        let pill_bg = if dark {
            gpui::white().alpha(0.08)
        } else {
            gpui::black().alpha(0.05)
        };
        let backdrop_alpha = if dark { 0.42 } else { 0.24 } * smoothstep(0.0, 0.85, t);
        let y_shift = if reduce { 0.0 } else { (1.0 - t) * 14.0 };
        let card_radius = self.prefs.card_radius(16.0);

        let progress_info = match &self.updater.status {
            UpdateStatus::Downloading {
                downloaded, total, ..
            } => Some((*downloaded, *total, false)),
            UpdateStatus::Installing { .. } => Some((1, 1, true)),
            _ => None,
        };
        let error_msg = match &self.updater.status {
            UpdateStatus::Error(e) => Some(e.clone()),
            _ => None,
        };
        let is_downloading = matches!(self.updater.status, UpdateStatus::Downloading { .. });
        let is_installing = self.updater.is_installing();
        let can_auto_install = mode == UpdateModalMode::UpdateAvailable
            && self
                .updater
                .available_info()
                .and_then(|i| i.download_url.as_ref())
                .is_some();

        let _ = window;
        let mut notes_col = v_flex().w_full().gap_2();
        for block in blocks {
            match block {
                ReleaseNoteBlock::Heading(h) => {
                    notes_col = notes_col.child(
                        h_flex()
                            .pt_1p5()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .w(px(3.0))
                                    .h(px(12.0))
                                    .rounded(px(999.0))
                                    .bg(accent),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(pal.text_primary)
                                    .child(h),
                            ),
                    );
                }
                ReleaseNoteBlock::Bullet(b) => {
                    notes_col = notes_col.child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .pl_1()
                            .child(
                                div()
                                    .mt(px(6.0))
                                    .w(px(4.5))
                                    .h(px(4.5))
                                    .rounded(px(999.0))
                                    .bg(pal.text_muted.alpha(0.75))
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .line_height(px(18.0))
                                    .text_color(pal.text_secondary)
                                    .child(b),
                            ),
                    );
                }
                ReleaseNoteBlock::Paragraph(p) => {
                    notes_col = notes_col.child(
                        div()
                            .text_xs()
                            .line_height(px(18.0))
                            .text_color(pal.text_secondary)
                            .child(p),
                    );
                }
            }
        }

        let card = v_flex()
            .id("day0-update-modal-card")
            .occlude()
            .relative()
            .top(px(y_shift))
            .opacity(smoothstep(0.0, 0.80, t))
            .w(px(468.0))
            .max_w(px(468.0))
            .rounded(px(card_radius))
            .bg(card_bg)
            .border_1()
            .border_color(card_border)
            .overflow_hidden()
            .when(glass, |el| el.shadow(glass_panel_shadows(&g)))
            .when(!glass, |el| el.shadow_lg())
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .when(glass, |el| el.child(render_glass_top_rim(card_radius, g.rim_light)))
            // 顶部：图标 + 标题 + 版本徽章 + 关闭按钮
            .child(
                h_flex()
                    .w_full()
                    .px_5()
                    .pt_4()
                    .pb_3p5()
                    .border_b_1()
                    .border_color(pal.grid_line)
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(44.0))
                            .h(px(44.0))
                            .rounded(px(11.0))
                            .shadow_sm()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(APP_ICON_ASSET).w(px(44.0)).h(px(44.0))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_bold()
                                    .text_color(pal.text_primary)
                                    .truncate()
                                    .child(title_text),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.5))
                                            .rounded(px(999.0))
                                            .bg(if mode == UpdateModalMode::UpdateAvailable {
                                                accent.alpha(if dark { 0.22 } else { 0.12 })
                                            } else {
                                                pill_bg
                                            })
                                            .text_size(px(10.5))
                                            .font_semibold()
                                            .text_color(if mode == UpdateModalMode::UpdateAvailable {
                                                accent
                                            } else {
                                                pal.text_secondary
                                            })
                                            .child(badge_text),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py(px(1.5))
                                            .rounded(px(999.0))
                                            .bg(pill_bg)
                                            .text_size(px(10.0))
                                            .font_medium()
                                            .text_color(pal.text_muted)
                                            .child(if mode == UpdateModalMode::UpdateAvailable {
                                                txt.update_new_badge
                                            } else {
                                                txt.update_notes_badge
                                            }),
                                    )
                                    .when(!date_text.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(pal.text_muted)
                                                .child(date_text),
                                        )
                                    }),
                            ),
                    )
                    .when(!is_installing, |row| {
                        row.child(
                            div()
                                .id("update-modal-close")
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(7.0))
                                .hover(|s| s.bg(pal.bg_hover))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(pal.text_muted)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_update_modal(cx);
                                }))
                                .child(Icon::new(IconName::Close).size(px(13.0))),
                        )
                    }),
            )
            // 中段：可滚动更新公告正文
            .child(
                div()
                    .w_full()
                    .max_h(px(300.0))
                    .overflow_y_scrollbar()
                    .child(div().px_5().py_3p5().child(notes_col)),
            )
            // 下载进度条 / 错误提示
            .when_some(progress_info, |el, (dl, tot, installing)| {
                let ratio = if installing {
                    1.0_f32
                } else if tot > 0 {
                    (dl as f32 / tot as f32).clamp(0.02, 1.0)
                } else {
                    0.35
                };
                let status_label = if installing {
                    txt.update_installing.to_string()
                } else if tot > 0 {
                    let pct = ((dl as f64 / tot as f64) * 100.0).round().clamp(0.0, 100.0) as u32;
                    format!(
                        "{} {pct}% · {} / {}",
                        txt.update_downloading,
                        format_bytes_mb(dl),
                        format_bytes_mb(tot)
                    )
                } else {
                    format!("{} · {}", txt.update_downloading, format_bytes_mb(dl))
                };
                el.child(
                    v_flex()
                        .w_full()
                        .px_5()
                        .pb_3()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_medium()
                                .text_color(pal.text_secondary)
                                .child(status_label),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(5.0))
                                .rounded(px(999.0))
                                .bg(pill_bg)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(px(428.0 * ratio))
                                        .rounded(px(999.0))
                                        .bg(accent),
                                ),
                        ),
                )
            })
            .when_some(error_msg, |el, msg| {
                el.child(
                    div()
                        .mx_5()
                        .mb_3()
                        .px_3()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(rgb(0xEF4444).alpha(if dark { 0.18 } else { 0.10 }))
                        .text_size(px(11.5))
                        .text_color(rgb(if dark { 0xFCA5A5 } else { 0xDC2626 }))
                        .child(msg),
                )
            })
            // 底部动作栏
            .child(
                h_flex()
                    .w_full()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(pal.grid_line)
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .when(
                                mode == UpdateModalMode::UpdateAvailable
                                    && !is_downloading
                                    && !is_installing,
                                |row| {
                                    row.child(
                                        div()
                                            .id("update-modal-skip")
                                            .h(px(28.0))
                                            .px_2p5()
                                            .rounded(px(7.5))
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_muted)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.skip_available_update(cx);
                                            }))
                                            .child(txt.update_skip_version),
                                    )
                                },
                            )
                            .child({
                                let url = github_url.clone();
                                h_flex()
                                    .id("update-modal-github")
                                    .h(px(28.0))
                                    .px_2p5()
                                    .rounded(px(7.5))
                                    .hover(|s| s.bg(pal.bg_hover))
                                    .cursor_pointer()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(pal.text_secondary)
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.open_external_url(&url);
                                    }))
                                    .child(txt.about_github)
                                    .child(Icon::new(IconName::ExternalLink).size(px(11.0)))
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .when(is_downloading, |row| {
                                row.child(
                                    div()
                                        .id("update-modal-cancel-dl")
                                        .h(px(28.0))
                                        .px_3()
                                        .rounded(px(8.0))
                                        .bg(pill_bg)
                                        .hover(|s| s.bg(pal.bg_hover))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(pal.text_primary)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_update_download(cx);
                                        }))
                                        .child(txt.sync_cancel),
                                )
                            })
                            .when(
                                mode == UpdateModalMode::UpdateAvailable
                                    && !is_downloading
                                    && !is_installing,
                                |row| {
                                    let url_fallback = github_url.clone();
                                    row.child(
                                        div()
                                            .id("update-modal-later")
                                            .h(px(28.0))
                                            .px_3()
                                            .rounded(px(8.0))
                                            .bg(pill_bg)
                                            .hover(|s| s.bg(pal.bg_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(pal.text_primary)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.close_update_modal(cx);
                                            }))
                                            .child(txt.update_later),
                                    )
                                    .child(
                                        h_flex()
                                            .id("update-modal-install")
                                            .h(px(28.0))
                                            .px_3p5()
                                            .rounded(px(8.0))
                                            .bg(accent)
                                            .hover(|s| s.bg(rgb(0xDC4F06)))
                                            .cursor_pointer()
                                            .items_center()
                                            .gap_1p5()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(gpui::white())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if can_auto_install {
                                                    this.start_update_download(cx);
                                                } else {
                                                    this.open_external_url(&url_fallback);
                                                }
                                            }))
                                            .child(if can_auto_install {
                                                txt.update_now
                                            } else {
                                                txt.update_open_github
                                            }),
                                    )
                                },
                            )
                            .when(mode == UpdateModalMode::WhatsNew, |row| {
                                row.child(
                                    div()
                                        .id("update-modal-got-it")
                                        .h(px(28.0))
                                        .px_4()
                                        .rounded(px(8.0))
                                        .bg(accent)
                                        .hover(|s| s.bg(rgb(0xDC4F06)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(gpui::white())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_update_modal(cx);
                                        }))
                                        .child(txt.update_got_it),
                                )
                            }),
                    ),
            );

        div()
            .id("day0-update-modal-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(gpui::black().alpha(backdrop_alpha))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_update_modal(cx);
                }),
            )
            .child(card)
            .into_any_element()
    }
}

pub(crate) const UPDATE_MODAL_SPRING: crate::kit::Spring = SPRING_REEL;

#[cfg(test)]
mod tests {
    use super::*;

    fn base64_decode(input: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = 0u32;
        let mut bits = 0u8;
        for b in input.bytes() {
            if b == b'=' {
                break;
            }
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => panic!("unexpected base64 byte: {b}"),
            };
            buf = (buf << 6) | (val as u32);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xFF) as u8);
            }
        }
        out
    }

    #[test]
    fn powershell_swap_script_utf16le_base64_and_special_path_quoting() {
        let staged = Path::new(r"C:\Users\林泽 O'Brien\AppData\Local\Temp\day0-update-v1.0-3\day0.exe");
        let current = Path::new("E:\\程序 100% & $test\\O'Day\\‘智能引号’\\中文目录\\day0.exe");
        let staging = Path::new(r"C:\Users\林泽 O'Brien\AppData\Local\Temp\day0-update-v1.0-3");

        let script = build_windows_swap_ps_script(4242, staged, current, staging);
        assert!(script.contains("$targetPid = 4242"));
        // Paths are Base64-UTF8 encoded so ASCII and Unicode single quotes can never break PS parsing
        assert!(!script.contains('‘'));
        assert!(!script.contains('’'));
        assert!(script.contains(&ps_utf8_path_expr(&staged.to_string_lossy())));
        assert!(script.contains(&ps_utf8_path_expr(&current.to_string_lossy())));
        assert!(script.contains(&ps_utf8_path_expr(&format!("{}.old", current.to_string_lossy()))));
        assert!(script.contains("Move-Item -LiteralPath $dst -Destination $bak -Force"));
        assert!(script.contains("Copy-Item -LiteralPath $src -Destination $dst -Force"));
        assert!(script.contains("Start-Process -FilePath $dst"));

        // Verify Base64 UTF-8 payload roundtrips exact path with Unicode smart quotes
        let dst_b64 = base64_encode(current.to_string_lossy().as_bytes());
        assert_eq!(
            String::from_utf8(base64_decode(&dst_b64)).unwrap(),
            current.to_string_lossy()
        );

        let encoded = encode_powershell_utf16le_base64(&script);
        let decoded_bytes = base64_decode(&encoded);
        assert_eq!(decoded_bytes.len() % 2, 0);
        let units: Vec<u16> = decoded_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let roundtrip = String::from_utf16(&units).unwrap();
        assert_eq!(roundtrip, script);
    }
}
