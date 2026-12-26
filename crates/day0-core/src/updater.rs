use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::model::AppLang;

pub const GITHUB_OWNER: &str = "hoangmaituan882-hue";
pub const GITHUB_REPO: &str = "Day0";
pub const GITHUB_REPO_URL: &str = "https://github.com/hoangmaituan882-hue/Day0";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/hoangmaituan882-hue/Day0/releases";
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/hoangmaituan882-hue/Day0/releases/latest";

/// 轻量语义化版本号（支持 `v1.0.0`、`1.2.3-rc.1`、`1.0.0+build`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                // 正式版高于同号预发布版（1.0.0 > 1.0.0-rc.1）
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ia = a.split('.');
    let mut ib = b.split('.');
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// 解析语义化版本字符串（容错前导 `v` / `V` 与省略 patch 如 `1.0`）。
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_string())),
        _ => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts
        .next()
        .map(|s| s.parse::<u64>())
        .transpose()
        .ok()?
        .unwrap_or(0);
    let patch = parts
        .next()
        .map(|s| s.parse::<u64>())
        .transpose()
        .ok()?
        .unwrap_or(0);
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// 规范化版本号为不含 `v` 的纯数字串（如 `v1.0.0` → `1.0.0`）。
pub fn normalize_version_str(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

/// 判断 `candidate` 是否严格新于 `current`。
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

/// 目标平台（决定从 GitHub Releases 资产列表中挑选安装包的类型）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ReleasePlatform {
    #[default]
    Windows,
    Android,
    Ios,
}

/// 从 GitHub Releases API 解析出的远端发布信息。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub body: String,
    pub html_url: String,
    pub published_at: String,
    pub published_date: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: u64,
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
struct GhReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAssetPayload>,
}

#[derive(Deserialize)]
struct GhAssetPayload {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// 解析 GitHub `/releases/latest` 返回的 JSON，并挑选适配 Windows x86_64 的安装包与 SHA-256 校验值。
pub fn parse_github_release_json(raw_json: &str) -> Result<ReleaseInfo, String> {
    parse_github_release_json_for(raw_json, ReleasePlatform::Windows)
}

/// 按目标平台解析 GitHub `/releases/latest` JSON 并挑选对应平台的安装包与 SHA-256。
pub fn parse_github_release_json_for(
    raw_json: &str,
    platform: ReleasePlatform,
) -> Result<ReleaseInfo, String> {
    let payload: GhReleasePayload =
        serde_json::from_str(raw_json).map_err(|e| format!("解析 GitHub 发布信息失败：{e}"))?;
    if payload.draft {
        return Err("最新 Release 仍为草稿状态".to_string());
    }
    let tag_name = payload.tag_name.trim().to_string();
    if tag_name.is_empty() || parse_semver(&tag_name).is_none() {
        return Err("无效的发布版本号".to_string());
    }
    let version = normalize_version_str(&tag_name);
    let title = if payload.name.trim().is_empty() {
        format!("Day0 v{version}")
    } else {
        payload.name.trim().to_string()
    };
    let body = payload.body.unwrap_or_default();
    let html_url = if payload.html_url.trim().is_empty() {
        format!("{GITHUB_RELEASES_URL}/tag/{tag_name}")
    } else {
        payload.html_url.trim().to_string()
    };
    let published_at = payload.published_at.unwrap_or_default();
    let published_date = published_at
        .split('T')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    let selected = match platform {
        ReleasePlatform::Windows => select_windows_asset(&payload.assets),
        ReleasePlatform::Android => select_android_asset(&payload.assets),
        ReleasePlatform::Ios => None,
    };
    let (asset_name, download_url, asset_size, asset_digest) = match selected {
        Some(a) => (
            Some(a.name.clone()),
            Some(a.browser_download_url.clone()),
            a.size,
            extract_sha256_from_digest(a.digest.as_deref()),
        ),
        None => (None, None, 0, None),
    };
    let sha256 = asset_digest.or_else(|| {
        extract_sha256_for_asset_in_body(&body, asset_name.as_deref()).or_else(|| {
            (platform == ReleasePlatform::Windows)
                .then(|| extract_sha256_from_body(&body))
                .flatten()
        })
    });

    Ok(ReleaseInfo {
        tag_name,
        version,
        title,
        body,
        html_url,
        published_at,
        published_date,
        asset_name,
        download_url,
        asset_size,
        sha256,
    })
}

fn select_android_asset(assets: &[GhAssetPayload]) -> Option<&GhAssetPayload> {
    if let Some(a) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("day0-android-arm64-v8a.apk"))
    {
        return Some(a);
    }
    if let Some(a) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".apk") && lower.contains("arm64")
    }) {
        return Some(a);
    }
    assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".apk"))
}

fn extract_sha256_for_asset_in_body(body: &str, asset_name: Option<&str>) -> Option<String> {
    let target = asset_name?.to_ascii_lowercase();
    for line in body.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains(&target) {
            continue;
        }
        for token in line.split(|c: char| !c.is_ascii_hexdigit()) {
            if is_sha256_hex(token) {
                return Some(token.to_ascii_lowercase());
            }
        }
    }
    None
}

fn select_windows_asset(assets: &[GhAssetPayload]) -> Option<&GhAssetPayload> {
    // 1. 首选标准归档名 `day0-windows-x86_64.zip`
    if let Some(a) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("day0-windows-x86_64.zip"))
    {
        return Some(a);
    }
    // 2. 匹配任意包含 windows 与 .zip 的资产
    if let Some(a) = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".zip") && (lower.contains("windows") || lower.contains("win64"))
    }) {
        return Some(a);
    }
    // 3. 回退到单文件 `day0.exe`
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("day0.exe"))
}

fn extract_sha256_from_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex = raw
        .strip_prefix("sha256:")
        .or_else(|| raw.strip_prefix("SHA256:"))
        .unwrap_or(raw)
        .trim();
    if is_sha256_hex(hex) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// 从 Release Notes 正文中提取 `SHA-256 ...: <64位十六进制>` 校验和。
pub fn extract_sha256_from_body(body: &str) -> Option<String> {
    for line in body.lines() {
        let upper = line.to_ascii_uppercase();
        if !upper.contains("SHA256") && !upper.contains("SHA-256") {
            continue;
        }
        for token in line.split(|c: char| !c.is_ascii_hexdigit()) {
            if is_sha256_hex(token) {
                return Some(token.to_ascii_lowercase());
            }
        }
    }
    None
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 校验更新下载 URL 是否为受信任的 GitHub HTTPS 域名，防止中间人或降级重定向。
pub fn is_trusted_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let (authority, remainder) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if !remainder.is_empty() && !remainder.starts_with('/') {
        return false;
    }
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host_raw = match authority.split_once(':') {
        Some((h, port)) => {
            if port != "443" {
                return false;
            }
            h
        }
        None => authority,
    };
    if host_raw.is_empty()
        || host_raw.starts_with('.')
        || host_raw.ends_with('.')
        || host_raw.contains("..")
        || !host_raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return false;
    }
    let host = host_raw.to_ascii_lowercase();
    if host == "github.com" || host == "api.github.com" {
        return true;
    }
    for suffix in [".github.com", ".githubusercontent.com"] {
        if let Some(prefix) = host.strip_suffix(suffix)
            && !prefix.is_empty()
            && !prefix.ends_with('.')
        {
            return true;
        }
    }
    false
}

/// 结构化更新公告块，供 GPUI / Flutter 原生排版渲染（无需引入完整 Markdown 渲染器）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "lowercase")]
pub enum ReleaseNoteBlock {
    Heading(String),
    Bullet(String),
    Paragraph(String),
}

/// 将 GitHub Release Markdown 整理为清晰的分节/要点块，自动剥离底部校验和杂项行。
pub fn parse_release_notes(markdown: &str) -> Vec<ReleaseNoteBlock> {
    let mut blocks = Vec::new();
    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line == "---" || line == "***" || line == "___" {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if (upper.starts_with("SHA-256") || upper.starts_with("SHA256"))
            && extract_sha256_from_body(line).is_some()
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            let text = strip_inline_md(rest.trim_start_matches('#').trim());
            if !text.is_empty() {
                blocks.push(ReleaseNoteBlock::Heading(text));
            }
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("• "))
        {
            let text = strip_inline_md(rest.trim());
            if !text.is_empty() {
                blocks.push(ReleaseNoteBlock::Bullet(text));
            }
            continue;
        }
        let text = strip_inline_md(line);
        if !text.is_empty() {
            blocks.push(ReleaseNoteBlock::Paragraph(text));
        }
    }
    blocks
}

fn strip_inline_md(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // 去掉 **bold** / __bold__ 与 `code` 符号，保留清晰纯文本
        if i + 1 < chars.len()
            && ((chars[i] == '*' && chars[i + 1] == '*')
                || (chars[i] == '_' && chars[i + 1] == '_'))
        {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            i += 1;
            continue;
        }
        // 简化 [label](url) -> label
        if chars[i] == '['
            && let Some(close_bracket) = chars[i + 1..].iter().position(|&c| c == ']') {
                let end_b = i + 1 + close_bracket;
                if end_b + 1 < chars.len() && chars[end_b + 1] == '('
                    && let Some(close_paren) = chars[end_b + 2..].iter().position(|&c| c == ')') {
                        for &ch in &chars[i + 1..end_b] {
                            out.push(ch);
                        }
                        i = end_b + 2 + close_paren + 1;
                        continue;
                    }
            }
        out.push(chars[i]);
        i += 1;
    }
    out.trim().to_string()
}

/// 内置 v1.2.0 正式版更新公告（离线查看或刚升级完成时即时展示）。
pub fn bundled_release_notes(lang: AppLang) -> (&'static str, &'static str) {
    match lang {
        AppLang::Zh => (
            "Day0 v1.2.0 正式版",
            "## 进阶重复规则与「仅修改 / 删除这一次」\n\
            - 完整支持自定义重复间隔（1–99）、每周多日、每月按日期（智能落月末）/ 按第 N 个或最后一个周几、每年（闰日智能落 2/28）及永不 / 截止日期 / 重复次数结束条件。\n\
            - 支持在桌面端与手机端编辑、拖拽、调整样式或删除重复日程时选择「仅此日程 / 此日程及之后 / 所有日程」，支持单次例外独立编辑、一键恢复为系列默认及单步原子撤销重做。\n\
            - 打通 SQLite v10 迁移、双端并发 EXDATE 三向自动无冲突合并、Google/iCloud 完整 RRULE 往返与中/日/英进阶自然语言解析。\n\
            \n\
            ## 日 ↔ 周 ↔ 月连续空间缩放变形（Pinch-to-Morph）\n\
            - 桌面端（触控板捏合 / Alt+滚轮 / 工具栏与快捷键 M / 月视图双击）与手机端（时间轴 7 天或 24px 橡皮筋突破进月 / 月视图双指张开原地展开 / 底部 Dock 切换）统一升级为连续空间形态变换。\n\
            - 单一标量 1:1 跟手追踪、松手速度交接弹簧落地、支持任意进度反向打断，并在开启减弱动效时自动降级为 160ms 纯透明交叉淡入淡出。\n\
            \n\
            ## 安全与稳定性加固\n\
            - 全面加固三向同步、备份校验、自动更新器、桌面拖拽与移动端边界场景，同时优化 Android arm64 FFI 动态库体积至 ~3.08 MB。",
        ),
        AppLang::Ja => (
            "Day0 v1.2.0 正式リリース",
            "## 高度な繰り返しルールと「この予定のみ変更 / 削除」\n\
            - カスタム間隔（1〜99）、複数曜日指定、毎月の日付（月末自動調整）/ 第 N・最終曜日、毎年（閏日調整）、および終了条件（なし / 日付 / 回数）に対応しました。\n\
            - デスクトップ・モバイル両方で繰り返し予定の編集・ドラッグ・スタイル変更・削除時に「この予定のみ / これ以降の予定 / すべての予定」を選択でき、単独例外の「シリーズに戻す」や一括 Undo/Redo にも対応しています。\n\
            - SQLite v10 移行、複数端末での EXDATE 自動マージ、Google / iCloud の RRULE / RECURRENCE-ID 往復、日中英の自然言語繰り返し解析まで一貫対応しました。\n\
            \n\
            ## 日 ↔ 週 ↔ 月の連続空間ピンチ変形（Pinch-to-Morph）\n\
            - デスクトップ（トラックパッドピンチ / Alt+ホイール / ツールバー・M キー / 月ビューダブルクリック）とモバイル（タイムラインからの連続縮小・月ビューでのピンチ拡大・Dock 切替）を空間連続モーフィングへ刷新しました。\n\
            - 指の動きに 1:1 追従し、離した瞬間の速度を引き継ぐスプリングで着地、途中の中断・反転にも完全対応。視差効果を減らす設定時は 160ms クロスフェードへ自動切替します。\n\
            \n\
            ## 安定性強化と軽量化\n\
            - 同期・バックアップ検証・自動更新・各種境界ケースを全面強化し、Android arm64 FFI ライブラリを約 3.08 MB に軽量化しました。",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_ordering() {
        assert!(is_newer_version("0.1.0", "v1.0.0"));
        assert!(is_newer_version("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer_version("1.0.0-beta.2", "1.0.0-beta.10"));
        assert!(is_newer_version("1.0.0", "1.0.1"));
        assert!(is_newer_version("1.0.9", "1.1.0"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(!is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("1.0.0", "1.0.0-rc.1"));
        assert_eq!(normalize_version_str("v1.0.0"), "1.0.0");
    }

    #[test]
    fn parses_github_release_with_digest_and_body_fallback() {
        let json = r###"{
            "tag_name": "v1.0.0",
            "name": "Day0 v1.0.0",
            "body": "## 新特性\n- 自动更新\n\nSHA-256 (day0-windows-x86_64.zip): `26d985c42e5a5d7feb9926ebb1c9be70759e2a82977b4eee2d07da825a9a6db1`",
            "html_url": "https://github.com/hoangmaituan882-hue/Day0/releases/tag/v1.0.0",
            "published_at": "2026-12-24T11:00:00Z",
            "draft": false,
            "assets": [
                {
                    "name": "day0-windows-x86_64.zip",
                    "browser_download_url": "https://github.com/hoangmaituan882-hue/Day0/releases/download/v1.0.0/day0-windows-x86_64.zip",
                    "size": 10485760,
                    "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                }
            ]
        }"###;
        let info = parse_github_release_json(json).expect("valid release");
        assert_eq!(info.version, "1.0.0");
        assert_eq!(info.published_date, "2026-12-24");
        assert_eq!(info.asset_name.as_deref(), Some("day0-windows-x86_64.zip"));
        assert_eq!(
            info.sha256.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );

        let blocks = parse_release_notes(&info.body);
        assert_eq!(
            blocks,
            vec![
                ReleaseNoteBlock::Heading("新特性".to_string()),
                ReleaseNoteBlock::Bullet("自动更新".to_string()),
            ]
        );
    }

    #[test]
    fn trusted_download_url_enforces_https_and_github_hosts() {
        assert!(is_trusted_download_url(
            "https://github.com/hoangmaituan882-hue/Day0/releases/download/v1.0.0/day0-windows-x86_64.zip"
        ));
        assert!(is_trusted_download_url(
            "https://github.com:443/hoangmaituan882-hue/Day0/releases/download/v1.0.0/day0.zip"
        ));
        assert!(is_trusted_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-123/foo.zip"
        ));
        assert!(!is_trusted_download_url(
            "http://github.com/hoangmaituan882-hue/Day0/releases/download/v1.0.0/day0.zip"
        ));
        assert!(!is_trusted_download_url("https://evil.example.com/day0.zip"));
        // Bypass vectors: query/fragment/backslash userinfo confusion, explicit userinfo, bad ports, malformed dots
        assert!(!is_trusted_download_url("https://evil.com?@github.com"));
        assert!(!is_trusted_download_url("https://evil.com#@github.com"));
        assert!(!is_trusted_download_url("https://evil.com\\@github.com"));
        assert!(!is_trusted_download_url("https://user@github.com/x"));
        assert!(!is_trusted_download_url("https://github.com:8443/x"));
        assert!(!is_trusted_download_url("https://github.com:/x"));
        assert!(!is_trusted_download_url("https://.github.com/x"));
        assert!(!is_trusted_download_url("https://github.com\\@evil.com/x"));
        assert!(!is_trusted_download_url("https://github.com?@evil.com:8443/x"));
        assert!(!is_trusted_download_url("https://github.com#@evil.com/x"));
        assert!(!is_trusted_download_url("https://github.com/a b"));
        assert!(!is_trusted_download_url("https://.githubusercontent.com/x"));
        assert!(!is_trusted_download_url("https://a..github.com/x"));
        assert!(!is_trusted_download_url("https://github.com./x"));
        assert!(!is_trusted_download_url("https://github.com \t/x"));
    }
}
