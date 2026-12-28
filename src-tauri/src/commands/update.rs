use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};

const GITHUB_REPO: &str = "211025787/AuroRec";
const GITHUB_API_URL: &str = "https://api.github.com/repos/211025787/AuroRec/releases/latest";
const USER_AGENT: &str = "AuroRec-Updater/1.0";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub tag_name: String,
    pub release_name: String,
    pub notes: String,
    pub published_at: String,
    pub html_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    downloaded: u64,
    total: u64,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

fn update_api_url() -> String {
    std::env::var("AURO_REC_UPDATE_API")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| GITHUB_API_URL.to_string())
}

fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

fn pick_installer_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    let has_ext = |asset: &&GithubAsset, ext: &str| asset.name.to_ascii_lowercase().ends_with(ext);
    assets
        .iter()
        .find(|asset| has_ext(asset, ".exe") && asset.name.to_ascii_lowercase().contains("setup"))
        .or_else(|| assets.iter().find(|asset| has_ext(asset, ".exe")))
        .or_else(|| assets.iter().find(|asset| has_ext(asset, ".msi")))
}

fn sanitize_installer_name(raw: &str, fallback_url: &str) -> Option<String> {
    let from_raw = std::path::Path::new(raw.trim())
        .file_name()
        .map(|name| name.to_string_lossy().to_string());
    let from_url = {
        let path = fallback_url.split(['?', '#']).next().unwrap_or("");
        path.rsplit('/').next().map(|name| name.to_string())
    };
    let base = from_raw
        .filter(|name| !name.trim().is_empty())
        .or(from_url)
        .unwrap_or_default();
    let cleaned: String = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let lower = cleaned.to_ascii_lowercase();
    if cleaned.is_empty() || !(lower.ends_with(".exe") || lower.ends_with(".msi")) {
        return None;
    }
    Some(cleaned)
}

fn check_update_blocking() -> AppResult<UpdateCheckResult> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let url = update_api_url();
    let mut response = self::updater_http::get(
        &url,
        &[
            ("User-Agent", USER_AGENT),
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
        6000,
        12000,
    )
    .map_err(AppError::msg)?;

    let status = response.status;
    let body = self::updater_http::read_body(&mut response, 2 * 1024 * 1024).map_err(AppError::msg)?;
    let text = String::from_utf8_lossy(&body).to_string();

    if status == 404 {
        return Ok(UpdateCheckResult {
            current_version,
            latest_version: String::new(),
            has_update: false,
            tag_name: String::new(),
            release_name: String::new(),
            notes: String::new(),
            published_at: String::new(),
            html_url: format!("https://github.com/{GITHUB_REPO}/releases"),
            asset_name: None,
            asset_url: None,
            asset_size: 0,
            message: Some("GitHub 尚未发布可用版本".to_string()),
        });
    }

    if status == 403 || status == 429 {
        let detail = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|value| value.get("message").and_then(|msg| msg.as_str()).map(|msg| msg.to_string()));
        let message = if detail.as_deref().map(|msg| msg.to_ascii_lowercase().contains("rate limit")).unwrap_or(false)
            || status == 429
        {
            "GitHub 访问受限（检查更新过于频繁），请稍后再试".to_string()
        } else {
            "GitHub 拒绝更新请求，请稍后再试".to_string()
        };
        return Err(AppError::msg(message));
    }

    if status != 200 {
        let detail = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|value| value.get("message").and_then(|msg| msg.as_str()).map(|msg| msg.to_string()));
        let message = match detail {
            Some(detail) if !detail.trim().is_empty() => format!("更新服务器返回错误（HTTP {status}）：{detail}"),
            _ => format!("更新服务器返回错误（HTTP {status}），请稍后再试"),
        };
        return Err(AppError::msg(message));
    }

    let release: GithubRelease = serde_json::from_str(&text)
        .map_err(|error| AppError::msg(format!("解析更新信息失败：{error}")))?;
    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let has_update = is_newer_version(&latest_version, &current_version);
    let asset = pick_installer_asset(&release.assets);
    let html_url = release
        .html_url
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases"));

    let message = if !has_update {
        Some("当前已是最新版本".to_string())
    } else if asset.is_none() {
        Some("该版本未提供 Windows 安装包，请前往 GitHub 发布页面下载".to_string())
    } else {
        None
    };

    Ok(UpdateCheckResult {
        current_version,
        has_update,
        tag_name: release.tag_name,
        latest_version,
        release_name: release.name.unwrap_or_default(),
        notes: release.body.unwrap_or_default(),
        published_at: release.published_at.unwrap_or_default(),
        html_url,
        asset_name: asset.map(|item| item.name.clone()),
        asset_url: asset.map(|item| item.browser_download_url.clone()),
        asset_size: asset.map(|item| item.size).unwrap_or(0),
        message,
    })
}

fn download_update_blocking(app: &AppHandle, url: &str, file_name: &str) -> AppResult<String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::msg("更新包地址无效"));
    }
    let name = sanitize_installer_name(file_name, url)
        .ok_or_else(|| AppError::msg("更新包格式不受支持，仅支持 .exe 或 .msi 安装包"))?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| AppError::msg(format!("无法获取更新缓存目录：{error}")))?;
    let update_dir = cache_dir.join("updates");
    std::fs::create_dir_all(&update_dir)?;
    let final_path = update_dir.join(&name);
    let part_path = update_dir.join(format!("{name}.part"));
    let _ = std::fs::remove_file(&part_path);

    let mut response = self::updater_http::get(
        url,
        &[
            ("User-Agent", USER_AGENT),
            ("Accept", "application/octet-stream"),
        ],
        10000,
        30000,
    )
    .map_err(|error| {
        let _ = std::fs::remove_file(&part_path);
        AppError::msg(error)
    })?;

    if response.status != 200 {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::msg(format!(
            "下载更新包失败（HTTP {}），请在 GitHub 发布页面手动下载",
            response.status
        )));
    }

    let total = response.content_length.unwrap_or(0);
    let _ = app.emit(
        "update-download-progress",
        DownloadProgress { downloaded: 0, total },
    );

    let mut file = File::create(&part_path)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let result: Result<(), String> = (|| {
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read])
                .map_err(|error| format!("写入更新包失败：{error}"))?;
            downloaded += read as u64;
            if last_emit.elapsed() >= Duration::from_millis(100) {
                last_emit = Instant::now();
                let _ = app.emit(
                    "update-download-progress",
                    DownloadProgress { downloaded, total },
                );
            }
        }
        Ok(())
    })();
    drop(file);

    if let Err(error) = result {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::msg(error));
    }
    if total > 0 && downloaded < total {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::msg("下载中断，请检查网络连接后重试"));
    }
    if downloaded == 0 {
        let _ = std::fs::remove_file(&part_path);
        return Err(AppError::msg("下载失败：更新包内容为空"));
    }
    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path)?;
    let _ = app.emit(
        "update-download-progress",
        DownloadProgress {
            downloaded,
            total: if total == 0 { downloaded } else { total },
        },
    );
    Ok(final_path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
pub async fn check_update() -> AppResult<UpdateCheckResult> {
    match tauri::async_runtime::spawn_blocking(check_update_blocking).await {
        Ok(result) => result,
        Err(error) => Err(AppError::msg(format!("检查更新任务失败：{error}"))),
    }
}

#[tauri::command]
pub async fn download_update(app: AppHandle, url: String, file_name: String) -> AppResult<String> {
    let handle = app.clone();
    match tauri::async_runtime::spawn_blocking(move || download_update_blocking(&handle, &url, &file_name))
        .await
    {
        Ok(result) => result,
        Err(error) => Err(AppError::msg(format!("下载更新任务失败：{error}"))),
    }
}

#[tauri::command]
pub fn install_update(app: AppHandle, path: String) -> AppResult<()> {
    let file = PathBuf::from(&path);
    if !file.is_file() {
        return Err(AppError::msg("更新安装包不存在，请重新下载"));
    }
    let extension = file
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    if extension != "exe" && extension != "msi" {
        return Err(AppError::msg("不支持的更新安装包格式"));
    }
    let spawned = if extension == "msi" {
        std::process::Command::new("msiexec")
            .arg("/i")
            .arg(&file)
            .spawn()
    } else {
        std::process::Command::new(&file).spawn()
    };
    spawned.map_err(|error| AppError::msg(format!("无法启动安装程序：{error}")))?;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(450));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command]
pub fn open_update_page(app: AppHandle, url: String) -> AppResult<()> {
    if !(url.starts_with("https://github.com/") || url.starts_with("http://127.0.0.1")) {
        return Err(AppError::msg("无效的发布页面地址"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| AppError::msg(format!("无法打开浏览器：{error}")))
}

/// Minimal synchronous HTTP client built on WinHTTP so the updater works
/// without adding extra TLS/HTTP crates. Supports HTTPS, system proxy and
/// automatic redirect handling (needed for GitHub release asset downloads).
#[cfg(target_os = "windows")]
pub mod updater_http {
    use super::*;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::Networking::WinHttp::*;

    pub struct HttpResponse {
        pub status: u32,
        pub content_length: Option<u64>,
        request: *mut c_void,
        connect: *mut c_void,
        session: *mut c_void,
    }

    impl Drop for HttpResponse {
        fn drop(&mut self) {
            unsafe {
                if !self.request.is_null() {
                    let _ = WinHttpCloseHandle(self.request);
                }
                if !self.connect.is_null() {
                    let _ = WinHttpCloseHandle(self.connect);
                }
                if !self.session.is_null() {
                    let _ = WinHttpCloseHandle(self.session);
                }
            }
        }
    }

    struct ParsedUrl {
        secure: bool,
        host: String,
        port: u16,
        path: String,
    }

    fn parse_url(url: &str) -> Result<ParsedUrl, String> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| "更新地址格式无效".to_string())?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err("不支持的更新地址协议".to_string()),
        };
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let default_port = if secure { 443 } else { 80 };
        let (host, port) = match authority.rsplit_once(':') {
            Some((host_part, port_part))
                if !host_part.contains(']') && port_part.chars().all(|ch| ch.is_ascii_digit()) && !port_part.is_empty() =>
            {
                let parsed = port_part
                    .parse::<u16>()
                    .map_err(|_| "更新地址端口无效".to_string())?;
                (host_part.to_string(), parsed)
            }
            _ => (authority.to_string(), default_port),
        };
        if host.is_empty() {
            return Err("更新地址缺少主机名".to_string());
        }
        Ok(ParsedUrl {
            secure,
            host,
            port,
            path: if path.is_empty() { "/".to_string() } else { path.to_string() },
        })
    }

    fn last_error_text() -> String {
        let code = unsafe { GetLastError().0 };
        match code {
            12002 | 12007 | 12029 | 12030 | 12031 | 12152 => {
                format!("无法连接更新服务器，请检查网络连接后重试（错误代码 {code}）")
            }
            12037 | 12038 | 12045 | 12057 => {
                format!("无法建立安全连接，请检查系统时间或网络代理设置（错误代码 {code}）")
            }
            12006 => format!("网络连接超时，请检查网络连接后重试（错误代码 {code}）"),
            _ => format!("网络请求失败，请检查网络连接后重试（错误代码 {code}）"),
        }
    }

    pub fn get(
        url: &str,
        headers: &[(&str, &str)],
        connect_timeout_ms: i32,
        receive_timeout_ms: i32,
    ) -> Result<HttpResponse, String> {
        let parsed = parse_url(url)?;
        let agent = HSTRING::from(USER_AGENT);
        let mut session = unsafe {
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
        if session.is_null() {
            session = unsafe {
                WinHttpOpen(
                    &agent,
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            };
        }
        if session.is_null() {
            return Err(last_error_text());
        }

        let open_result: Result<HttpResponse, String> = (|| {
            unsafe {
                WinHttpSetTimeouts(
                    session,
                    connect_timeout_ms,
                    connect_timeout_ms,
                    10000,
                    receive_timeout_ms,
                )
                .map_err(|_| last_error_text())?;
            }
            let host = HSTRING::from(parsed.host.as_str());
            let connect = unsafe { WinHttpConnect(session, &host, parsed.port, 0) };
            if connect.is_null() {
                return Err(last_error_text());
            }

            let verb = HSTRING::from("GET");
            let path = HSTRING::from(parsed.path.as_str());
            let flags = WINHTTP_OPEN_REQUEST_FLAGS(if parsed.secure {
                WINHTTP_FLAG_SECURE.0
            } else {
                0
            });
            let request = unsafe {
                WinHttpOpenRequest(
                    connect,
                    &verb,
                    &path,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    flags,
                )
            };
            if request.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(connect);
                }
                return Err(last_error_text());
            }
            let mut response = HttpResponse {
                status: 0,
                content_length: None,
                request,
                connect,
                session: std::ptr::null_mut(),
            };
            // Allow redirects (GitHub release downloads redirect to a CDN).
            let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
            let policy_bytes = unsafe {
                std::slice::from_raw_parts(&policy as *const u32 as *const u8, std::mem::size_of::<u32>())
            };
            let _ = unsafe {
                WinHttpSetOption(
                    Some(response.request as *const c_void),
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    Some(policy_bytes),
                )
            };

            if !headers.is_empty() {
                let mut header_text = String::new();
                for (key, value) in headers {
                    header_text.push_str(key);
                    header_text.push_str(": ");
                    header_text.push_str(value);
                    header_text.push_str("\r\n");
                }
                let header_wide: Vec<u16> = header_text.encode_utf16().collect();
                if unsafe {
                    WinHttpAddRequestHeaders(
                        response.request,
                        &header_wide,
                        WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                    )
                }
                .is_err()
                {
                    return Err(last_error_text());
                }
            }

            if unsafe { WinHttpSendRequest(response.request, None, None, 0, 0, 0) }.is_err() {
                return Err(last_error_text());
            }
            if unsafe { WinHttpReceiveResponse(response.request, std::ptr::null_mut()) }.is_err() {
                return Err(last_error_text());
            }

            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            let _ = unsafe {
                WinHttpQueryHeaders(
                    response.request,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some(&mut status as *mut u32 as *mut c_void),
                    &mut status_len,
                    std::ptr::null_mut(),
                )
            };
            response.status = status;

            let mut length: u32 = 0;
            let mut length_size = std::mem::size_of::<u32>() as u32;
            if unsafe {
                WinHttpQueryHeaders(
                    response.request,
                    WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some(&mut length as *mut u32 as *mut c_void),
                    &mut length_size,
                    std::ptr::null_mut(),
                )
            }
            .is_ok()
                && length > 0
            {
                response.content_length = Some(length as u64);
            }
            Ok(response)
        })();

        // Keep session alive until response is dropped, even on error paths.
        match open_result {
            Ok(mut response) => {
                response.session = session;
                Ok(response)
            }
            Err(error) => {
                unsafe {
                    let _ = WinHttpCloseHandle(session);
                }
                Err(error)
            }
        }
    }

    impl HttpResponse {
        pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
            let mut available: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(self.request, &mut available) }.is_err() {
                return Err(last_error_text());
            }
            if available == 0 || buffer.is_empty() {
                return Ok(0);
            }
            let to_read = available.min(buffer.len() as u32);
            let mut read: u32 = 0;
            if unsafe {
                WinHttpReadData(
                    self.request,
                    buffer.as_mut_ptr() as *mut c_void,
                    to_read,
                    &mut read,
                )
            }
            .is_err()
            {
                return Err(last_error_text());
            }
            Ok(read as usize)
        }
    }

    pub fn read_body(response: &mut HttpResponse, max_bytes: usize) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        let mut buffer = [0u8; 16 * 1024];
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buffer[..read]);
            if body.len() > max_bytes {
                return Err("更新信息响应内容过大".to_string());
            }
        }
        Ok(body)
    }
}

#[cfg(not(target_os = "windows"))]
pub mod updater_http {
    pub struct HttpResponse {
        pub status: u32,
        pub content_length: Option<u64>,
    }

    impl HttpResponse {
        pub fn read(&mut self, _buffer: &mut [u8]) -> Result<usize, String> {
            Err("当前平台暂不支持在线更新".to_string())
        }
    }

    pub fn get(
        _url: &str,
        _headers: &[(&str, &str)],
        _connect_timeout_ms: i32,
        _receive_timeout_ms: i32,
    ) -> Result<HttpResponse, String> {
        Err("当前平台暂不支持在线更新".to_string())
    }

    pub fn read_body(_response: &mut HttpResponse, _max_bytes: usize) -> Result<Vec<u8>, String> {
        Err("当前平台暂不支持在线更新".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare_handles_prefixes() {
        assert!(is_newer_version("v1.2.0", "1.0.0"));
        assert!(is_newer_version("1.0.10", "1.0.2"));
        assert!(!is_newer_version("v1.0.0", "1.0.0"));
        assert!(!is_newer_version("0.9.9", "1.0.0"));
        assert!(is_newer_version("2.0.0-beta.1", "1.9.9"));
    }

    #[test]
    fn installer_asset_prefers_setup_exe() {
        let assets = vec![
            GithubAsset {
                name: "AuroRec_1.2.0_x64_en-US.msi".into(),
                browser_download_url: "https://example.com/a.msi".into(),
                size: 20,
            },
            GithubAsset {
                name: "AuroRec_1.2.0_x64-setup.exe".into(),
                browser_download_url: "https://example.com/b.exe".into(),
                size: 10,
            },
            GithubAsset {
                name: "portable.zip".into(),
                browser_download_url: "https://example.com/c.zip".into(),
                size: 5,
            },
        ];
        assert_eq!(
            pick_installer_asset(&assets).map(|asset| asset.name.as_str()),
            Some("AuroRec_1.2.0_x64-setup.exe")
        );
    }

    #[test]
    fn sanitize_installer_name_rejects_unsupported() {
        assert_eq!(
            sanitize_installer_name("AuroRec_1.0.0_x64-setup.exe", "https://x/y").as_deref(),
            Some("AuroRec_1.0.0_x64-setup.exe")
        );
        assert_eq!(
            sanitize_installer_name("../../evil.exe", "https://x/y").as_deref(),
            Some("evil.exe")
        );
        assert_eq!(sanitize_installer_name("notes.txt", "https://x/y/notes.txt"), None);
        assert_eq!(
            sanitize_installer_name("", "https://x/AuroRec_1.2.0_x64-setup.exe?token=1").as_deref(),
            Some("AuroRec_1.2.0_x64-setup.exe")
        );
    }
}
