//! 提权执行、结果回传与系统重启。
//!
//! 写显卡注册表需要管理员权限，而主界面平时以普通权限运行（这样开机自启
//! 不会弹 UAC）。所以保存/恢复时把请求写进临时 JSON，用 `runas` 动词重新
//! 启动自己来执行；提权进程把结果写回另一个 JSON，主进程读到后刷新界面。

use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

use crate::gpu::ApplyReport;
use crate::registry::wide;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestMode {
    Apply,
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub mode: RequestMode,
    #[serde(default)]
    pub index: String,
    #[serde(default)]
    pub name: String,
    /// 改名时是否注册"登录时自动重新应用"的计划任务（仅 Apply 用）。
    #[serde(default = "default_true")]
    pub keep_after_reboot: bool,
}

fn default_true() -> bool {
    true
}

fn temp_file(tag: &str) -> PathBuf {
    env::temp_dir().join(format!("yomios-gpu-{tag}-{}.json", std::process::id()))
}

pub fn request_path() -> PathBuf {
    temp_file("request")
}

pub fn result_path() -> PathBuf {
    temp_file("result")
}

/// 把请求写进临时文件，返回路径。
pub fn write_request(request: &Request) -> Result<PathBuf> {
    let path = request_path();
    fs::write(&path, serde_json::to_string(request)?)
        .with_context(|| format!("写入 {} 失败", path.display()))?;
    Ok(path)
}

/// 以管理员身份启动自己（会弹 UAC）。不等待它结束。
pub fn launch_elevated(exe: &Path, args: &str) -> Result<()> {
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let parameters = wide(args);

    let instance = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(parameters.as_ptr()),
            PCWSTR::null(),
            SW_HIDE,
        )
    };

    // ShellExecute 约定：返回值 <= 32 表示失败（用户取消 UAC 也是其中之一）。
    if instance.0 as isize <= 32 {
        bail!("启动提权进程失败（代码 {}）", instance.0 as isize);
    }
    Ok(())
}

/// 轮询等待提权进程写出的结果文件。
pub fn wait_for_result(path: &Path, timeout: Duration) -> Option<ApplyReport> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(report) = serde_json::from_str::<ApplyReport>(&text) {
                return Some(report);
            }
        }
        thread::sleep(Duration::from_millis(150));
    }
    None
}

/// 计划重启（默认留 10 秒，方便反悔）。
pub fn schedule_reboot(seconds: u32) -> Result<()> {
    // CREATE_NO_WINDOW：不弹控制台窗口。
    Command::new("shutdown")
        .creation_flags(0x0800_0000)
        .args([
            "/r",
            "/t",
            &seconds.to_string(),
            "/c",
            "显卡名称修改将在重启后生效",
        ])
        .spawn()
        .context("无法调用 shutdown.exe")?;
    Ok(())
}

/// 取消已计划的重启。
pub fn cancel_reboot() -> Result<()> {
    Command::new("shutdown")
        .creation_flags(0x0800_0000)
        .arg("/a")
        .spawn()
        .context("无法调用 shutdown.exe")?;
    Ok(())
}
