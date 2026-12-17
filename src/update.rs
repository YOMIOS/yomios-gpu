//! 检查新版本：直接读 GitHub Release，不需要自建服务。
//!
//! 用的是 GitHub 官方的"最新 Release"接口（匿名即可，60 次/小时/出口 IP）：
//! `https://api.github.com/repos/<owner>/<repo>/releases/latest`
//! 走 WinHTTP，自动跟随系统代理（PAC / 系统代理设置），不引入新的依赖。
//!
//! 仓库坐标由 [`GITHUB_REPO`] 指定；留空时不检查（也可以用环境变量
//! `YOMIOS_GPU_REPO` 临时覆盖，排查用）。

use std::ffi::c_void;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::registry::wide;

/// 仓库坐标，形如 `yomi/yomios-gpu`。留空表示不检查更新。
pub const GITHUB_REPO: &str = "YOMIOS/yomios-gpu";

/// 项目主页。
pub const PROJECT_URL: &str = "https://github.com/YOMIOS/yomios-gpu";

/// QQ 群号。
pub const QQ_GROUP: &str = "316345270";

/// 实际使用的仓库坐标：环境变量 `YOMIOS_GPU_REPO` 优先，其次是常量。
/// 没配置时返回 `None`。
pub fn repo() -> Option<String> {
    let from_env = std::env::var("YOMIOS_GPU_REPO").unwrap_or_default();
    let repo = if from_env.trim().is_empty() {
        GITHUB_REPO.trim().to_string()
    } else {
        from_env.trim().to_string()
    };
    (!repo.is_empty()).then_some(repo)
}

/// 当前版本（编译时从 Cargo.toml 取）。
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// 一次检查的结果。
#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub repo: String,
    /// 当前版本。
    pub current: String,
    /// 线上最新版本（去掉 tag 前面的 `v`）。
    pub latest: String,
    /// 线上版本是否比当前新。
    pub newer: bool,
    /// Release 页面地址。
    pub page_url: String,
    /// 安装包直链（Release 里挂了 .exe 时才有）。
    pub download_url: Option<String>,
    /// 更新说明（Release body）。
    pub notes: String,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// 向 GitHub 查询最新 Release。
///
/// 仓库还没有发布任何 Release（HTTP 404）时返回 `Ok(None)`，不算失败。
pub fn check() -> Result<Option<UpdateInfo>> {
    let Some(repo) = repo() else {
        bail!("尚未配置 GitHub 仓库地址");
    };

    let path = format!("/repos/{repo}/releases/latest");
    let agent = format!("yomios-gpu/{}", current_version());
    let body = match https_get(
        "api.github.com",
        &path,
        &[
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", agent.as_str()),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
    ) {
        Ok(body) => body,
        Err(err) => {
            // 404：仓库不存在 / 是私有的 / 还没发布 Release —— 当作"没有新版本"。
            if err.to_string().contains("HTTP 404") {
                return Ok(None);
            }
            return Err(err).with_context(|| format!("请求 GitHub 接口失败（{path}）"));
        }
    };

    let release: GhRelease =
        serde_json::from_str(&body).context("解析 GitHub 返回的 JSON 失败")?;

    let latest = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let download_url = release
        .assets
        .iter()
        .find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
        .map(|asset| asset.browser_download_url.clone());

    Ok(Some(UpdateInfo {
        newer: is_newer(&latest, current_version()),
        repo,
        current: current_version().to_string(),
        latest,
        page_url: release.html_url,
        download_url,
        notes: release.body.unwrap_or_default(),
    }))
}

/// `latest` 是否比 `current` 新。只比数字段，`1.2.3-beta` 视作 `1.2.3`。
fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(version: &str) -> [u64; 3] {
        let mut out = [0u64; 3];
        for (slot, chunk) in out
            .iter_mut()
            .zip(version.split(|c: char| !c.is_ascii_digit()))
        {
            if chunk.is_empty() {
                continue;
            }
            *slot = chunk.parse().unwrap_or(0);
        }
        out
    }

    let (latest, current) = (parts(latest), parts(current));
    for index in 0..3 {
        if latest[index] != current[index] {
            return latest[index] > current[index];
        }
    }
    false
}

/// 用默认浏览器打开一个链接。
pub fn open_url(url: &str) -> Result<()> {
    let verb = wide("open");
    let file = wide(url);
    let instance = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute 约定：返回值 <= 32 表示失败。
    if instance.0 as isize <= 32 {
        bail!("打开链接失败（代码 {}）", instance.0 as isize);
    }
    Ok(())
}

/// WinHTTP 句柄，Drop 时自动关闭。
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// 发一个 HTTPS GET，返回响应体（UTF-8）。
fn https_get(host: &str, path: &str, headers: &[(&str, &str)]) -> Result<String> {
    const MAX_BODY: usize = 4 * 1024 * 1024;

    unsafe {
        let agent = wide(&format!("yomios-gpu/{}", current_version()));
        // AUTOMATIC_PROXY：跟随系统代理 / PAC 设置。
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            bail!("WinHttpOpen 失败");
        }
        let session = Handle(session);
        let _ = WinHttpSetTimeouts(session.0, 8_000, 8_000, 10_000, 15_000);

        let host_wide = wide(host);
        let connect = WinHttpConnect(session.0, PCWSTR(host_wide.as_ptr()), 443, 0);
        if connect.is_null() {
            bail!("WinHttpConnect 失败（{host}）");
        }
        let connect = Handle(connect);

        let verb = wide("GET");
        let object = wide(path);
        let request = WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(object.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            bail!("WinHttpOpenRequest 失败");
        }
        let request = Handle(request);

        let header_text: String = headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        let header_wide = wide(&header_text);
        // 传了显式长度就不能把结尾的 0 也算进去，否则 WinHTTP 报"参数错误"。
        let header_slice = &header_wide[..header_wide.len().saturating_sub(1)];
        WinHttpSendRequest(request.0, Some(header_slice), None, 0, 0, 0)
            .context("发送请求失败")?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).context("接收响应失败")?;

        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let mut header_index = 0u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            &mut header_index,
        )
        .context("读取 HTTP 状态码失败")?;

        let mut body: Vec<u8> = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available)
                .context("查询可读数据失败")?;
            if available == 0 {
                break;
            }
            let mut buffer = vec![0u8; available as usize];
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr() as *mut c_void,
                available,
                &mut read,
            )
            .context("读取响应体失败")?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buffer[..read as usize]);
            if body.len() >= MAX_BODY {
                break;
            }
        }

        if status != 200 {
            let hint = match status {
                403 => "（可能被限流：匿名接口每个出口 IP 每小时 60 次）",
                404 => "（仓库不存在或还没有发布 Release）",
                _ => "",
            };
            bail!("GitHub 返回 HTTP {status}{hint}");
        }

        Ok(String::from_utf8_lossy(&body).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
        assert!(!is_newer("1.0.0-beta", "1.0.0"));
        assert!(is_newer("1.0.1-beta", "1.0.0"));
    }
}
